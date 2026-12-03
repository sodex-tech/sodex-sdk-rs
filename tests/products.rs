#![cfg(feature = "http")]

use alloy::signers::Signer;
use alloy::{primitives::Signature, signers::local::PrivateKeySigner};
use http_body_util::{BodyExt, Full};
use hyper::{
    Request, Response,
    body::{Bytes, Incoming},
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use sodex_sdk::{
    Address, B256, ErrorKind, Network, NetworkConfig,
    relayer::{RelayCall, RelayerClient, TransactionState},
    rewards::{RewardAction, RewardQuery, RewardsClient},
    wealth::{FundQuery, WealthClient},
};
use std::{
    convert::Infallible,
    sync::atomic::{AtomicUsize, Ordering},
};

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

use tokio::net::TcpListener;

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
];

#[tokio::test]
async fn products_route_and_decode_service_envelopes() {
    let signer = PrivateKeySigner::from_slice(&[0x28; 32]).unwrap();
    let address = signer.address();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = NetworkConfig::new(Network::Mainnet)
        .with_gateway(&format!("http://{}", listener.local_addr().unwrap()))
        .unwrap();
    let server = tokio::spawn(async move {
        loop {
            let (socket, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let service = service_fn(move |request| async move {
                    Ok::<_, Infallible>(response(request, address).await)
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(socket), service)
                    .await;
            });
        }
    });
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

    let trading = sodex_sdk::trading::TradingClient::new(config.clone()).unwrap();
    use sodex_sdk::trading::authorization::{Authorization, KeyPolicy, RegisterKey};
    for name in ["ok-missing", "ok-null", "ok-object", "ok-markets"] {
        let request = Authorization::Register(RegisterKey {
            account_id: 42,
            name: name.into(),
            public_key: Address::repeat_byte(7),
            expires_at: 0,
            policy: KeyPolicy::Standard,
        });
        let result = trading.authorize(address, &request, &signer).await.unwrap();
        assert_eq!(result["status"], "submitted");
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
    server.abort();
}

async fn response(request: Request<Incoming>, owner: Address) -> Response<Full<Bytes>> {
    const CHALLENGE: &str = "wallet challenge\n\nwhitespace preserved ";
    let (parts, body) = request.into_parts();
    let result = match parts.uri.path() {
        path if path.starts_with("/api/v1/user/") && path.ends_with("/api-keys") => {
            let request: Value =
                serde_json::from_slice(&body.collect().await.unwrap().to_bytes()).unwrap();
            if request["name"] == "preflight" {
                use sodex_sdk::trading::authorization::{Authorization, KeyPolicy, RegisterKey};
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
                assert_eq!(
                    signature.recover_address_from_prehash(&digest).unwrap(),
                    owner
                );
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
