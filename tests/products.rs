#![cfg(feature = "http")]

use ErrorKind::{BusinessRejected as Rejected, SubmissionUnknown as Unknown};
use alloy::signers::Signer;
use alloy::{primitives::Signature, signers::local::PrivateKeySigner};
use http_body_util::{BodyExt, Full};
use hyper::{
    Method, Request, Response,
    body::{Bytes, Incoming},
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use sodex_sdk::{
    Address, B256, ErrorKind, Market, Network, NetworkConfig,
    mirror::{
        MirrorClient,
        types::{BridgeDepositOrder, DepositRefund, SignedDepositRefund},
    },
    relayer::{RelayCall, RelayerClient, TransactionState},
    rewards::{RewardAction, RewardQuery, RewardsClient},
    trading::{
        TradingClient,
        authorization::{Authorization, BuilderApproval, KeyPolicy, RegisterKey},
        signing::prepare_revoke_key,
    },
    wealth::{FundQuery, WealthClient},
};
use std::{
    future::Future,
    sync::atomic::{AtomicUsize, Ordering},
};
use tokio::{net::TcpListener, task::JoinHandle};

struct CountingSigner(PrivateKeySigner, AtomicUsize);

#[async_trait::async_trait]
impl Signer for CountingSigner {
    async fn sign_hash(&self, hash: &B256) -> alloy::signers::Result<Signature> {
        self.1.fetch_add(1, Ordering::Relaxed);
        self.0.sign_hash(hash).await
    }
    fn address(&self) -> Address {
        self.0.address()
    }
    fn chain_id(&self) -> Option<u64> {
        self.0.chain_id()
    }
    fn set_chain_id(&mut self, chain_id: Option<u64>) {
        self.0.set_chain_id(chain_id);
    }
}
const AUTH_VALIDATION: &[(&str, &str, ErrorKind)] = &[
    (
        "parameter",
        "invalid parameter: accountID",
        ErrorKind::BusinessRejected,
    ),
    (
        "nonce-header",
        "X-API-Nonce is required in header",
        ErrorKind::BusinessRejected,
    ),
    (
        "sign-header",
        "X-API-Sign is invalid",
        ErrorKind::BusinessRejected,
    ),
    (
        "chain-header",
        "X-API-Chain is invalid",
        ErrorKind::BusinessRejected,
    ),
    (
        "request",
        "invalid request body: malformed JSON",
        ErrorKind::BusinessRejected,
    ),
    (
        "signature",
        "invalid signature",
        ErrorKind::BusinessRejected,
    ),
    ("nonce", "invalid nonce", ErrorKind::BusinessRejected),
    ("auth", "unauthorized", ErrorKind::BusinessRejected),
    (
        "internal",
        "internal server error: invalid account",
        ErrorKind::SubmissionUnknown,
    ),
    (
        "engine",
        "invalid parameter: engine unavailable",
        ErrorKind::SubmissionUnknown,
    ),
    (
        "partial",
        "perps: X-API-Nonce is invalid",
        ErrorKind::SubmissionUnknown,
    ),
    ("key", "publicKey is invalid", Rejected),
    ("builder-spot", "spot builder account not found", Rejected),
    ("engine-suffix", "engine: publicKey is invalid", Unknown),
];

async fn product_gateway<F, Fut>(handler: F) -> (NetworkConfig, JoinHandle<()>)
where
    F: Fn(Request<Incoming>) -> Fut + Clone + Send + 'static,
    Fut: Future<Output = Option<Response<Full<Bytes>>>> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = NetworkConfig::new(Network::Mainnet)
        .with_gateway(&format!("http://{}", listener.local_addr().unwrap()))
        .unwrap();
    let server = tokio::spawn(async move {
        loop {
            let (socket, _) = listener.accept().await.unwrap();
            let handler = handler.clone();
            tokio::spawn(async move {
                let service = service_fn(move |request| {
                    let reply = handler(request);
                    async move { reply.await.ok_or("scripted connection drop") }
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(socket), service)
                    .await;
            });
        }
    });
    (config, server)
}

async fn scripted_post(
    path: String,
    wire: Value,
    status: u16,
    reply: &'static str,
    check_headers: impl Fn(&hyper::HeaderMap) + Clone + Send + 'static,
) -> (NetworkConfig, JoinHandle<()>) {
    product_gateway(move |request| {
        assert_eq!(request.method(), Method::POST);
        assert_eq!(request.uri().path(), path);
        check_headers(request.headers());
        let wire = wire.clone();
        async move {
            assert_eq!(request_json(request.into_body()).await, wire);
            let body = Full::new(Bytes::from_static(reply.as_bytes()));
            Response::builder().status(status).body(body).ok()
        }
    })
    .await
}

#[tokio::test]
async fn products_route_and_decode_service_envelopes() {
    let signer = PrivateKeySigner::from_slice(&[0x28; 32]).unwrap();
    let address = signer.address();
    let (config, server) =
        product_gateway(move |request| async move { Some(response(request, address).await) }).await;
    let relayer = RelayerClient::new(config.clone()).unwrap();
    let call = RelayCall {
        target: Address::repeat_byte(4),
        calldata: vec![1, 2, 3, 4].into(),
        integration_id: "example".into(),
    };
    let err = relayer.submit(&call).await.unwrap_err();
    assert_eq!(err.kind, ErrorKind::BusinessRejected);
    assert!(err.message.contains("40001"));
    assert_eq!(
        relayer.status(B256::repeat_byte(1)).await.unwrap()["status_code"],
        3
    );
    let status = relayer
        .transaction_status(B256::repeat_byte(1))
        .await
        .unwrap();
    assert_eq!(status.state(), TransactionState::Confirmed);
    assert_eq!(status.replaced_by_hash, None);
    let missing = relayer
        .transaction_status(B256::repeat_byte(2))
        .await
        .unwrap_err();
    assert_eq!(missing.kind, ErrorKind::BusinessRejected);
    assert!(missing.message.contains("40001"));
    let wrong_hash = B256::repeat_byte(3);
    let mismatched = relayer.status(wrong_hash).await.unwrap_err();
    assert_eq!(mismatched.kind, ErrorKind::DecodeFailed);
    assert_eq!(mismatched.reference.unwrap(), wrong_hash.to_string());
    assert_eq!(
        relayer
            .transaction_status(B256::repeat_byte(4))
            .await
            .unwrap_err()
            .kind,
        ErrorKind::ConnectionFailed
    );
    assert!(RelayerClient::new(NetworkConfig::new(Network::Testnet)).is_err());

    let rewards = RewardsClient::new(config.clone()).unwrap();
    let limited = rewards.lottery_metadata().await.unwrap_err();
    assert_eq!(limited.kind, ErrorKind::BusinessRejected);
    assert!(limited.message.ends_with(": reward request limit exceeded"));
    let invalid_body = rewards.lottery_feed(&[]).await.unwrap_err();
    assert_eq!(invalid_body.kind, ErrorKind::BusinessRejected);
    assert_eq!(invalid_body.retry_after_seconds, Some(7));
    assert_eq!(
        invalid_body.message,
        "gateway returned HTTP 429 Too Many Requests"
    );
    assert_eq!(rewards.sign_in(&signer).await.unwrap(), "sample-token");
    let counting = CountingSigner(signer.clone(), AtomicUsize::new(0));
    let error = rewards
        .sign_in_with_review(&counting, |message| {
            assert_eq!(message, "wallet challenge\n\nwhitespace preserved ");
            Err(sodex_sdk::Error::new(
                ErrorKind::InvalidInput,
                "declined by reviewer",
            ))
        })
        .await
        .unwrap_err();
    assert_eq!(error.message, "declined by reviewer");
    assert_eq!(counting.1.load(Ordering::Relaxed), 0);

    let limited = RewardsClient::new(config.clone().with_max_response_bytes(12).unwrap()).unwrap();
    let error = limited.challenge(address).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::DecodeFailed);
    assert!(error.message.contains("byte limit"));
    let error = limited
        .execute(
            RewardAction::OpenTreasure,
            &json!({"count":1}),
            "sample-token",
        )
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::SubmissionUnknown);
    assert!(error.reference.unwrap().starts_with("local:"));
    let query = RewardQuery::PointsSummary;
    assert_eq!(
        rewards.query(query, &[], None).await.unwrap_err().kind,
        ErrorKind::MissingConfiguration
    );
    assert_eq!(
        rewards
            .query(query, &[], Some("sample-token"))
            .await
            .unwrap()["totalPoints"],
        42
    );
    assert_eq!(
        rewards
            .query(RewardQuery::CybereatorProfile(7), &[], None)
            .await
            .unwrap()["profile"],
        7
    );

    let points = rewards.points_summary("sample-token").await.unwrap();
    assert_eq!(points.total_points.as_u64(), Some(42));
    let job = rewards
        .execute_job(
            RewardAction::OpenTreasure,
            &json!({"count":1}),
            "sample-token",
        )
        .await
        .unwrap();
    assert_eq!(job.job_id, 7);
    let invalid_job = rewards
        .execute_job(
            RewardAction::OpenTreasure,
            &json!({"count":2}),
            "sample-token",
        )
        .await
        .unwrap_err();
    assert_eq!(invalid_job.kind, ErrorKind::SubmissionUnknown);
    assert!(invalid_job.reference.unwrap().starts_with("local:"));
    let raw = rewards
        .execute(
            RewardAction::OpenTreasure,
            &json!({"count":1}),
            "sample-token",
        )
        .await
        .unwrap();
    assert_eq!(raw["futureField"], 42);
    let incomplete = rewards
        .execute(
            RewardAction::OpenTreasure,
            &json!({"count":3}),
            "sample-token",
        )
        .await
        .unwrap_err();
    assert_eq!(incomplete.kind, ErrorKind::SubmissionUnknown);
    assert_eq!(incomplete.reference.as_deref(), Some("8"));

    let trading = TradingClient::new(config.clone()).unwrap();
    for name in ["ok-missing", "ok-null", "ok-object", "ok-markets"] {
        let request = Authorization::Register(RegisterKey {
            account_id: 42,
            name: name.into(),
            public_key: Address::repeat_byte(7),
            expires_at: 0,
            policy: KeyPolicy::Standard,
        });
        let result = trading.authorize(address, &request, &signer).await.unwrap();
        assert_eq!(result.status, "submitted");
    }
    for (name, expected) in [
        ("zero-failed", ErrorKind::SubmissionUnknown),
        ("zero-market", ErrorKind::SubmissionUnknown),
        ("zero-error", ErrorKind::SubmissionUnknown),
        ("partial-400", ErrorKind::SubmissionUnknown),
        ("empty-400", ErrorKind::SubmissionUnknown),
        ("invalid-400", ErrorKind::SubmissionUnknown),
        ("market-unavailable", ErrorKind::SubmissionUnknown),
        ("rate-limited", ErrorKind::SubmissionUnknown),
        ("preflight", ErrorKind::BusinessRejected),
        ("quota", ErrorKind::BusinessRejected),
        ("unknown-429", ErrorKind::SubmissionUnknown),
        ("empty-429", ErrorKind::SubmissionUnknown),
        ("spot-partial", ErrorKind::SubmissionUnknown),
        ("mixed-results", ErrorKind::SubmissionUnknown),
        ("no-reason", ErrorKind::SubmissionUnknown),
        ("unrecognized", ErrorKind::SubmissionUnknown),
    ]
    .into_iter()
    .chain(AUTH_VALIDATION.iter().map(|&(name, _, kind)| (name, kind)))
    {
        let request = Authorization::Register(RegisterKey {
            account_id: 42,
            name: name.into(),
            public_key: Address::repeat_byte(7),
            expires_at: 0,
            policy: KeyPolicy::Standard,
        });
        let error = if name == "preflight" {
            trading
                .authorize_with_nonce(address, &request, &signer, 1_800_000_000_003)
                .await
        } else {
            trading.authorize(address, &request, &signer).await
        }
        .unwrap_err();
        assert_eq!(error.kind, expected, "{name}");
        assert!(error.reference.is_some());
        if expected == ErrorKind::SubmissionUnknown {
            assert!(error.message.contains("check both Spot and Perps"));
        }
        if matches!(name, "quota" | "empty-429" | "unknown-429" | "rate-limited") {
            assert_eq!(error.http_status, Some(429));
        }
        if name.ends_with("-400") {
            assert_eq!(error.http_status, Some(400));
        }
        if name == "empty-429" {
            assert_eq!(error.retry_after_seconds, Some(17));
        }
        if name == "quota" {
            assert_eq!(error.retry_after_seconds, Some(5));
        }
    }
    assert!(
        trading
            .builder_summary(address, &[])
            .await
            .unwrap()
            .is_none()
    );

    let wealth = WealthClient::new(config).unwrap();
    assert!(wealth.fund_summaries(&[]).await.unwrap().is_empty());
    let fund = wealth.fund("EXAMPLE", FundQuery::Info, &[]).await.unwrap();
    assert_eq!(fund["fundType"], "escrow_vault");
    #[cfg(feature = "evm")]
    assert_eq!(
        sodex_sdk::evm::vault::Vault::from_fund(&fund)
            .unwrap()
            .address,
        Address::repeat_byte(4)
    );
    let trader = trading.trader(42, &signer);
    let outcome = trader.revoke_api_key_both("dual-revoke").await;
    assert_eq!(outcome.spot.unwrap().status, "submitted");
    let error = outcome.perps.unwrap_err();
    assert_eq!(error.kind, ErrorKind::BusinessRejected);
    assert!(error.message.contains("API key not found"));
    for (id, detail) in [
        ("101", "from msg"),
        ("102", "from error"),
        ("103", "from message"),
    ] {
        let error = rewards.lottery_job("sample-token", id).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::BusinessRejected);
        assert_eq!(error.message, format!("rewards code -1: {detail}"));
    }
    server.abort();
}

fn signed_headers(headers: &hyper::HeaderMap, prefix: &str) -> (u64, Signature) {
    let nonce = headers["x-api-nonce"].to_str().unwrap().parse().unwrap();
    let encoded = headers["x-api-sign"].to_str().unwrap();
    assert_ne!(nonce, 0);
    let signature = encoded.strip_prefix(prefix).unwrap().parse().unwrap();
    (nonce, signature)
}

async fn request_json(body: Incoming) -> Value {
    serde_json::from_slice(&body.collect().await.unwrap().to_bytes()).unwrap()
}

#[tokio::test]
async fn single_market_registration_wire_contract_and_errors() {
    use KeyPolicy::{Builder, DisabledPermissions, Standard};
    use Market::{Perps, Spot};
    const KEY: &str = "0xabcdef00000000000000000000000000000000cd";
    const NONCE: u64 = 123;
    let signer = PrivateKeySigner::from_slice(&[0x28; 32]).unwrap();
    let owner = signer.address();
    let builder = Builder(BuilderApproval { id: 456, fee: 10 });
    let ok = r#"{"code":0}"#;
    let existing = r#"{"code":-1,"error":"API public key already exists"}"#;
    let engine = r#"{"code":-1,"error":"internal server error: engine error"}"#;
    let engine_limit = r#"{"code":-1,"error":"Too many requests. Please try again later."}"#;
    let quota = r#"{"code":429,"error":"Rate limit exceeded"}"#;
    let contradictory = r#"{"code":0,"data":{"success":false}}"#;
    let rejected = |detail| Some((Rejected, detail));
    let unknown = |detail| Some((Unknown, detail));
    for (policy, status, reply, expected) in [
        (Standard, 200, ok, None),
        (builder, 200, ok, None),
        (DisabledPermissions(3), 200, ok, None),
        (Standard, 200, existing, rejected("already exists")),
        (Standard, 200, engine, unknown("internal server error")),
        (Standard, 429, quota, rejected("Rate limit exceeded")),
        (Standard, 429, engine_limit, unknown("Too many requests")),
        (Standard, 200, contradictory, unknown("contradictory")),
    ] {
        let mut wire = json!({"accountID":42,"name":"desk","type":1,"publicKey":KEY,"expiresAt":0});
        let expiry = 1_800_000_000_000_u64;
        let builder = json!({"id":456,"fee":10});
        let market = if matches!(policy, Standard) {
            Spot
        } else {
            Perps
        };
        match policy {
            Builder(_) => {
                wire["builder"] = builder;
                wire["expiresAt"] = json!(expiry);
            }
            DisabledPermissions(_) => wire["permissions"] = json!(3),
            Standard => {}
        }
        let key = RegisterKey {
            account_id: 42,
            name: "desk".into(),
            public_key: KEY.parse().unwrap(),
            expires_at: wire["expiresAt"].as_u64().unwrap(),
            policy,
        };
        let network = Network::Mainnet;
        let chain = network.chain_id();
        let digest = Authorization::Register(key.clone())
            .digest(network, chain, NONCE)
            .unwrap();
        let path = format!("/api/v1/{}/accounts/api-keys", market.name());
        let (config, server) = scripted_post(path, wire, status, reply, move |headers| {
            assert_eq!(headers["x-api-chain"], chain.to_string());
            let (nonce, signature) = signed_headers(headers, "0x02");
            assert_eq!(nonce, NONCE);
            assert_eq!(
                signature.recover_address_from_prehash(&digest).unwrap(),
                owner
            );
        })
        .await;
        let client = TradingClient::new(config).unwrap();
        let result = client
            .register_api_key_with_nonce(owner, market, &key, &signer, NONCE)
            .await;
        let reference = format!("{owner}:{}:register_api_key:{NONCE}", market.name());
        if let Some((kind, detail)) = expected {
            let error = result.unwrap_err();
            assert_eq!(error.kind, kind, "{error}");
            assert!(error.message.contains(detail), "{error}");
            assert_eq!(error.reference.as_deref(), Some(reference.as_str()));
        } else {
            let receipt = result.unwrap();
            assert_eq!(receipt.status, "submitted");
            assert_eq!(receipt.reference, reference);
            assert!(receipt.data.is_null() && receipt.items.is_empty());
        }
        server.abort();
    }
}

const REFUND_EXPIRY: u64 = 1_800_000_000;
const REFUND_NONCE: [u8; 16] = 0xabu128.to_be_bytes();

fn rejected_deposit(payer: Address) -> BridgeDepositOrder {
    let fixture = json!({"chain":"BASE_ETH","token":"BASE_USDC","txHash":"0xAbC","eventIndex":"",
        "coinSymbol":"USDC","sender":payer,"receiver":"Custody","amount":"1","decimals":6,
        "creditToSpot":false,"amlStatus":"Rejected"});
    serde_json::from_value(fixture).unwrap()
}

#[tokio::test]
async fn mirror_refund_signs_the_exact_request_and_classifies_outcomes() {
    let signer = PrivateKeySigner::from_slice(&[0x28; 32]).unwrap();
    let owner = signer.address();
    let order = rejected_deposit(owner);
    let refund = DepositRefund::from_rejected_order(&order, owner, REFUND_NONCE, REFUND_EXPIRY);
    let refund = refund.unwrap();
    let signed = refund.sign(&signer).await.unwrap();
    signed.validate().unwrap();
    let account = owner.to_checksum(None);
    let message = format!(
        "SoSoValue Custody Refund v2\naudience: sodex-mirror-server:prod\naccount: {account}\nchain: BASE_ETH\ntoken: BASE_USDC\ntxHash: 0xAbC\nn: \nto: {account}\nnonce: 000000000000000000000000000000ab\nexpiryTime: {REFUND_EXPIRY}"
    );
    let signature: Signature = signed.account_sign.parse().unwrap();
    assert_eq!(signature.recover_address_from_msg(message).unwrap(), owner);
    let wire = json!({"account":account,"chain":"BASE_ETH","token":"BASE_USDC","txHash":"0xAbC",
        "eventIndex":"","refundAddress":account,"nonce":"000000000000000000000000000000ab",
        "expiryTime":REFUND_EXPIRY.to_string(),"accountSign":signature.to_string()});
    let send = r#"{"code":-1,"error":"send Mirror request: context deadline exceeded"}"#;
    let missing = r#"{"code":-1,"error":"missing Mirror response data"}"#;
    let rejected = r#"{"code":"-1","message":"invalid signature"}"#;
    for (status, reply, detail) in [
        (200, r#"{"code":0,"data":{}}"#, ""),
        (422, rejected, "invalid signature"),
        (200, send, "send Mirror request:"),
        (200, missing, "missing Mirror response data"),
        (200, r#"{"code":0}"#, "missing its data object"),
        (0, "null", "gateway response unavailable"),
    ] {
        let path = "/api/v1/user/deposit/refund".into();
        let (config, server) = scripted_post(path, wire.clone(), status, reply, |headers| {
            assert_eq!(headers["content-type"], "application/json");
        })
        .await;
        let mirror = MirrorClient::new(config).unwrap();
        let result = mirror.submit_deposit_refund(&signed).await;
        if detail.is_empty() {
            assert_eq!(json!(result.unwrap()), json!({}));
        } else {
            let error = result.unwrap_err();
            let kind = if status == 422 { Rejected } else { Unknown };
            assert_eq!(error.kind, kind, "{error}");
            assert!(error.message.contains(detail), "{error}");
            assert_eq!(error.reference.as_deref(), Some("BASE_ETH:0xAbC:"));
            assert_eq!(error.http_status, (status == 422).then_some(status));
        }
        server.abort();
    }
}

#[test]
fn mirror_refund_rejects_invalid_fields_and_recovery_bytes_before_transport() {
    use alloy::primitives::U256;
    use std::{
        pin::pin,
        task::{Context, Poll, Waker},
    };

    let payer = Address::repeat_byte(1);
    let order = rejected_deposit(payer);
    let build = |order, payer, expiry| {
        DepositRefund::from_rejected_order(order, payer, REFUND_NONCE, expiry)
    };
    let invalid = ErrorKind::InvalidInput;
    let mut accepted = order.clone();
    accepted.aml_status = "Accepted".into();
    let mut untrimmed = order.clone();
    untrimmed.chain.insert(0, ' ');
    for (invalid_order, who, expiry) in [
        (&accepted, payer, REFUND_EXPIRY),
        (&order, Address::ZERO, REFUND_EXPIRY),
        (&order, payer, 0),
        (&untrimmed, payer, REFUND_EXPIRY),
    ] {
        let error = build(invalid_order, who, expiry).unwrap_err();
        assert_eq!(error.kind, invalid);
    }
    let refund = build(&order, payer, REFUND_EXPIRY).unwrap();
    let other = Address::repeat_byte(7).to_string();
    for (field, value) in [
        ("txHash", "0xAbC "),
        ("eventIndex", "7\n8"),
        ("account", "bad payer"),
        ("refundAddress", &other),
        ("nonce", "000000000000000000000000000000AB"),
        ("expiryTime", "01800000000"),
    ] {
        let mut wire = json!(refund);
        wire[field] = json!(value);
        let request: DepositRefund = serde_json::from_value(wire).unwrap();
        assert_eq!(
            request.signing_message().unwrap_err().kind,
            invalid,
            "{field}"
        );
    }
    let mut bytes = Signature::new(U256::ONE, U256::ONE, false).as_bytes();
    bytes[64] = 0x25;
    let account_sign = alloy::hex::encode_prefixed(bytes);
    assert!(account_sign.parse::<Signature>().is_ok());
    let signed = SignedDepositRefund {
        refund,
        account_sign,
    };
    let mirror = MirrorClient::new(NetworkConfig::default()).unwrap();
    // A ready error on the first poll proves that validation precedes transport.
    let context = &mut Context::from_waker(Waker::noop());
    let result = pin!(mirror.submit_deposit_refund(&signed)).poll(context);
    assert!(
        matches!(result, Poll::Ready(Err(e)) if e.kind == invalid && e.message.contains("accountSign"))
    );
}

async fn response(request: Request<Incoming>, owner: Address) -> Response<Full<Bytes>> {
    const CHALLENGE: &str = "wallet challenge\n\nwhitespace preserved ";
    let (parts, body) = request.into_parts();
    let result = match parts.uri.path() {
        path @ ("/api/v1/spot/accounts/api-keys" | "/api/v1/perps/accounts/api-keys") => {
            assert_eq!(parts.method, Method::DELETE);
            assert_eq!(
                request_json(body).await,
                json!({"accountID":42,"name":"dual-revoke"})
            );
            let spot = path.contains("/spot/");
            let market = if spot { Market::Spot } else { Market::Perps };
            let (nonce, signature) = signed_headers(&parts.headers, "0x01");
            let action = prepare_revoke_key(Network::Mainnet, market, 42, "dual-revoke").unwrap();
            let recovered = signature
                .recover_address_from_prehash(&action.digest(nonce))
                .unwrap();
            assert_eq!(recovered, owner);
            if spot {
                json!({"code":0})
            } else {
                json!({"code":-1,"error":"API key not found"})
            }
        }

        path if path.starts_with("/api/v1/lottery/job/") => {
            assert_eq!(parts.method, Method::GET);
            assert_eq!(parts.headers["authorization"], "Bearer sample-token");
            match path.rsplit('/').next().unwrap() {
                "101" => json!({"code":-1,"msg":"from msg","error":"ignored","message":"ignored"}),
                "102" => json!({"code":-1,"error":"from error","message":"ignored"}),
                "103" => json!({"code":-1,"message":"from message"}),
                _ => unreachable!(),
            }
        }

        path if path.starts_with("/api/v1/user/") && path.ends_with("/api-keys") => {
            let request: Value =
                serde_json::from_slice(&body.collect().await.unwrap().to_bytes()).unwrap();
            if request["name"] == "preflight" {
                let nonce = 1_800_000_000_003;
                let network = Network::Mainnet;
                assert_eq!(
                    parts.headers["x-api-nonce"]
                        .to_str()
                        .unwrap()
                        .parse::<u64>()
                        .unwrap(),
                    nonce
                );
                assert_eq!(
                    parts.headers["x-api-chain"]
                        .to_str()
                        .unwrap()
                        .parse::<u64>()
                        .unwrap(),
                    network.chain_id()
                );
                let authorization = Authorization::Register(RegisterKey {
                    account_id: 42,
                    name: "preflight".into(),
                    public_key: Address::repeat_byte(7),
                    expires_at: 0,
                    policy: KeyPolicy::Standard,
                });
                let signature: Signature = parts.headers["x-api-sign"]
                    .to_str()
                    .unwrap()
                    .strip_prefix("0x02")
                    .unwrap()
                    .parse()
                    .unwrap();
                let digest = authorization
                    .digest(network, network.chain_id(), nonce)
                    .unwrap();
                let recovered = signature.recover_address_from_prehash(&digest).unwrap();
                assert_eq!(recovered, owner);
            }
            let name = request["name"].as_str().unwrap();
            if let Some((_, message, _)) = AUTH_VALIDATION.iter().find(|(case, _, _)| *case == name)
            {
                return Response::new(Full::new(Bytes::from(
                    json!({"code":-1,"error":message}).to_string(),
                )));
            }
            match name {
                "zero-failed" => json!({"code":0,"data":{"failed":["spot"]}}),
                "zero-market" => json!({"code":0,"data":{"spot":{"code":0},"perps":{"code":-1}}}),
                "ok-missing" => json!({"code":0}),
                "ok-null" => json!({"code":0, "data": null}),
                "ok-object" => json!({"code":0, "data": {"registered":true}}),
                "ok-markets" => json!({"code":0, "data": {"spot":{"code":0},"perps":{"code":0}}}),
                "zero-error" => json!({"code":0,"data":{"error":"invalid signature"}}),
                name @ ("partial-400" | "empty-400" | "invalid-400") => {
                    let body = match name {
                        "partial-400" => r#"{"message":"perps: service unavailable"}"#,
                        "invalid-400" => "gateway unavailable",
                        _ => "",
                    };
                    return Response::builder()
                        .status(400)
                        .body(Full::new(Bytes::from_static(body.as_bytes())))
                        .unwrap();
                }
                "mixed-results" => {
                    json!({"code":-1,"error":"invalid account","data":{"spot":{"code":0},"perps":{"code":-1}}})
                }
                "spot-partial" => json!({"code":-1,"error":"spot:invalid account"}),
                "no-reason" => json!({"code":-1}),
                "unrecognized" => json!({"code":-1,"error":"backend unavailable"}),
                "empty-429" => {
                    return Response::builder()
                        .status(429)
                        .header(hyper::header::RETRY_AFTER, "17")
                        .body(Full::new(Bytes::new()))
                        .unwrap();
                }
                "market-unavailable" => json!({"code":-1,"error":"perps: service unavailable"}),
                "preflight" => json!({"code":-1,"error":"invalid account"}),
                name => {
                    let data = if name == "quota" {
                        json!({"code":429,"error":"Rate limit exceeded","data":{"retryAfter":5}})
                    } else if name == "unknown-429" {
                        json!({"code":429,"error":"unknown quota source"})
                    } else {
                        json!({"code":-1,"error":"Too many requests. Please try again later."})
                    };
                    return Response::builder()
                        .status(429)
                        .body(Full::new(Bytes::from(data.to_string())))
                        .unwrap();
                }
            }
        }
        "/api/v1/relayer/tx" => {
            assert_eq!(parts.method, hyper::Method::POST);
            let data: Value =
                serde_json::from_slice(&body.collect().await.unwrap().to_bytes()).unwrap();
            assert_eq!(data["integration_id"], "example");
            json!({"status":"40001","message":"integration ID is not allowed"})
        }
        "/api/v1/relayer/tx/status" => {
            let query = parts.uri.query().unwrap();
            if query == format!("tx_hash={}", B256::repeat_byte(1))
                || query == format!("tx_hash={}", B256::repeat_byte(3))
            {
                json!({"status":"1","message":"OK","result":{"hash":B256::repeat_byte(1),"status":"TxStatusConfirmed","status_code":3,"replaced_by_hash":""}})
            } else if query == format!("tx_hash={}", B256::repeat_byte(4)) {
                json!({"status":"500","message":"internal error"})
            } else {
                json!({"status":"40001","message":"transaction not found"})
            }
        }
        "/api/v1/auth/nonce" => json!({"code":0,"data":{"message":CHALLENGE}}),
        "/api/v1/lottery/meta" | "/api/v1/lottery/feed" => {
            let body = if parts.uri.path().ends_with("meta") {
                r#"{"code":429,"msg":"reward request limit exceeded"}"#
            } else {
                "not JSON"
            };
            return Response::builder()
                .status(hyper::StatusCode::TOO_MANY_REQUESTS)
                .header(hyper::header::RETRY_AFTER, "7")
                .body(Full::new(Bytes::from_static(body.as_bytes())))
                .unwrap();
        }
        "/api/v1/auth/verify" => {
            let data: Value =
                serde_json::from_slice(&body.collect().await.unwrap().to_bytes()).unwrap();
            assert_eq!(data["message"], CHALLENGE);
            let signature = data["signature"]
                .as_str()
                .unwrap()
                .parse::<Signature>()
                .unwrap();
            assert_eq!(
                signature
                    .recover_address_from_msg(CHALLENGE.as_bytes())
                    .unwrap(),
                owner
            );
            json!({"code":0,"data":{"accessToken":"sample-token"}})
        }
        "/api/v1/sopoints/summary" => {
            assert_eq!(parts.headers["authorization"], "Bearer sample-token");
            json!({"code":0,"data":{"totalPoints":42,"referralPoints":0,"currentTier":"Starter","rank":1,"totalUser":10}})
        }
        "/api/v1/lottery/treasure/open" => {
            assert_eq!(parts.headers["authorization"], "Bearer sample-token");
            assert_eq!(parts.method, hyper::Method::POST);
            let data: Value =
                serde_json::from_slice(&body.collect().await.unwrap().to_bytes()).unwrap();
            if data["count"] == 1 {
                json!({"code":0,"data":{"jobId":7,"kind":"treasure","status":"pending","futureField":42}})
            } else if data["count"] == 3 {
                json!({"code":0,"data":{"jobId":8,"kind":"treasure"}})
            } else {
                json!({"code":0,"data":{"kind":"treasure","status":"pending"}})
            }
        }
        "/api/v1/cybereator/profile/7" => json!({"profile":7}),
        "/api/v1/wealth/funds" => json!({"code":0,"data":null}),
        "/api/v1/wealth/funds/EXAMPLE" => {
            json!({"code":0,"data":{"fundType":"escrow_vault","contracts":{"vault":Address::repeat_byte(4),"asset":Address::repeat_byte(5)}}})
        }
        path if path.starts_with("/api/v1/user/") && path.ends_with("/builder/summary") => {
            json!({"code":0,"data":null})
        }
        _ => panic!("unexpected request {}", parts.uri),
    };
    Response::new(Full::new(Bytes::from(result.to_string())))
}

#[cfg(feature = "evm")]
#[test]
fn vault_and_token_use_independent_eip712_domains_and_nonces() {
    use sodex_sdk::{
        U256,
        evm::vault::{deposit_digest, permit_digest, redeem_digest},
    };
    // Reference digest uses Keccak and ABI word padding.
    let owner = Address::repeat_byte(0x33);
    let spender = Address::repeat_byte(0x44);
    let amount = U256::from(500);
    let deadline = U256::from(1800000000);
    let referral = B256::repeat_byte(0x55);
    let token_domain = B256::repeat_byte(0x11);
    let vault_domain = B256::repeat_byte(0x22);
    let permit = permit_digest(
        token_domain,
        owner,
        spender,
        amount,
        U256::from(9),
        deadline,
    );
    let deposit = deposit_digest(
        vault_domain,
        owner,
        amount,
        U256::from(17),
        deadline,
        referral,
    );
    let redeem = redeem_digest(
        vault_domain,
        owner,
        amount,
        U256::from(17),
        deadline,
        referral,
    );
    assert_eq!(
        permit.to_string(),
        "0x505de30a34391dd7a0f398013dc2fa5a9bde330cf9b1b097cc0582ad904ba8e2"
    );
    assert_eq!(
        deposit.to_string(),
        "0x37c64af652494aa2c0f3c1bfd9f112ab78117ad3c660ffaa40d9bbba5a096f3d"
    );
    assert_eq!(
        redeem.to_string(),
        "0x3886777997a22d0b2272feddb26ba5011ed79395916036d2af0c7d963a1a1c76"
    );
}

#[cfg(feature = "evm")]
#[test]
fn wealth_builder_fee_wire_layout() {
    use sodex_sdk::{Address, B256, evm::vault::BuilderFeeData};
    let fee = BuilderFeeData {
        builder: Address::repeat_byte(0x11),
        fee_rate: 500,
        max_fee_rate: 2000,
    };
    let wire: B256 = "0x000000000000000007d001f41111111111111111111111111111111111111111"
        .parse()
        .unwrap();
    assert_eq!(fee.encode().unwrap(), wire);
    assert_eq!(BuilderFeeData::decode(wire).unwrap(), fee);
    assert!(
        BuilderFeeData {
            max_fee_rate: 2001,
            ..fee
        }
        .encode()
        .is_err()
    );
    assert!(BuilderFeeData::decode(B256::repeat_byte(0xff)).is_err());
}
