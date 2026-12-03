use sodex_sdk::{
    Decimal, Network, U256,
    mirror::WithdrawalCommand,
    trading::transfer::{Transfer, TransferCoin, TransferRoute},
};

#[test]
fn transfer_routes_preserve_reference_and_precision() {
    for (route, kind) in [
        (TransferRoute::SpotToEvm, 2),
        (TransferRoute::SpotToPerps, 3),
        (TransferRoute::PerpsToSpot, 5),
    ] {
        let mut request = Transfer {
            id: 1234,
            from_account_id: 42,
            coin: TransferCoin {
                id: 0,
                name: "vUSDC".into(),
                precision: 6,
            },
            amount: "1.000001".parse().unwrap(),
            route,
        };
        let action = request.prepare(Network::Testnet).unwrap();
        assert_eq!(action.reference(), "1234");
        assert_eq!(action.market(), route.market());
        assert_eq!(
            action.body(),
            format!(
                r#"{{"id":1234,"fromAccountID":42,"toAccountID":999,"coinID":0,"amount":"1.000001","type":{kind}}}"#
            )
        );
        request.amount = "0.0000001".parse().unwrap();
        assert!(request.prepare(Network::Testnet).is_err());
        request.amount = -Decimal::ONE;
        assert!(request.prepare(Network::Testnet).is_err());
    }
}

#[cfg(feature = "evm")]
#[test]
fn valuechain_deposit_and_signed_transaction_preview() {
    use alloy::{
        consensus::{SignableTransaction, TxEnvelope, TxLegacy},
        eips::eip2718::Encodable2718,
        signers::{SignerSync, local::PrivateKeySigner},
    };
    use sodex_sdk::{
        Address, Market, U256,
        evm::{CLOB_GATEWAY, inspect_signed_transaction, trading_deposit},
    };
    let signer = PrivateKeySigner::from_slice(&[0x38; 32]).unwrap();
    let deposit = trading_deposit(
        signer.address(),
        Address::ZERO,
        U256::from(7),
        Market::Perps,
    )
    .unwrap();
    assert_eq!(deposit.to, CLOB_GATEWAY);
    assert_eq!(deposit.value, U256::from(7));
    assert_eq!(deposit.data.len(), 4 + 4 * 32);
    let tx = TxLegacy {
        chain_id: Some(Network::Testnet.chain_id()),
        nonce: 2,
        gas_price: 1,
        gas_limit: 60000,
        to: deposit.to.into(),
        value: deposit.value,
        input: deposit.data.clone(),
    };
    let signature = signer.sign_hash_sync(&tx.signature_hash()).unwrap();
    let raw = TxEnvelope::from(tx.into_signed(signature)).encoded_2718();
    let preview = inspect_signed_transaction(Network::Testnet, &raw).unwrap();
    assert_eq!(preview.from, signer.address());
    assert_eq!(preview.data, deposit.data);
    assert!(inspect_signed_transaction(Network::Mainnet, &raw).is_err());
    assert!(inspect_signed_transaction(Network::Testnet, &[raw, vec![0]].concat()).is_err());
}

fn withdrawal() -> WithdrawalCommand {
    WithdrawalCommand {
        asset: "USDC".into(),
        chain: "BASE_ETH".into(),
        receiver: "receiver:tag".into(),
        raw_amount: U256::from(7),
        route_type: 1,
        route_memo: "bridge:α".into(),
        return_to_clob: true,
    }
}

#[test]
fn mirror_withdrawal_encoding_has_exact_dynamic_fields() {
    use alloy::sol_types::{SolType, sol_data};
    let command = withdrawal();
    type Command = (
        sol_data::String,
        sol_data::String,
        sol_data::String,
        sol_data::Uint<256>,
        sol_data::Uint<8>,
        sol_data::String,
        sol_data::Bool,
    );
    assert_eq!(
        Command::abi_decode_params(&command.encode().unwrap()).unwrap(),
        (
            command.asset,
            command.chain,
            command.receiver,
            command.raw_amount,
            command.route_type,
            command.route_memo,
            command.return_to_clob
        )
    );
}

#[cfg(feature = "http")]
#[test]
fn mirror_client_requires_mainnet() {
    use sodex_sdk::{NetworkConfig, mirror::MirrorClient};
    assert!(MirrorClient::new(NetworkConfig::new(Network::Testnet)).is_err());
}

#[test]
fn mirror_digest_binds_each_field() {
    use std::collections::HashSet;
    let command = withdrawal();
    let nonce = U256::from(11);
    let deadline = U256::from(1_800_000_000);
    let mut digests = HashSet::from([command.permit_digest(nonce, deadline).unwrap()]);
    for variant in [
        WithdrawalCommand {
            asset: "ETH".into(),
            ..withdrawal()
        },
        WithdrawalCommand {
            chain: "ETH".into(),
            ..withdrawal()
        },
        WithdrawalCommand {
            receiver: "receiver:other".into(),
            ..withdrawal()
        },
        WithdrawalCommand {
            raw_amount: U256::MAX,
            ..withdrawal()
        },
        WithdrawalCommand {
            route_type: 0,
            ..withdrawal()
        },
        WithdrawalCommand {
            route_memo: String::new(),
            ..withdrawal()
        },
        WithdrawalCommand {
            return_to_clob: false,
            ..withdrawal()
        },
    ] {
        assert!(digests.insert(variant.permit_digest(nonce, deadline).unwrap()));
    }
    assert!(digests.insert(command.permit_digest(U256::MAX, deadline).unwrap()));
    assert!(digests.insert(command.permit_digest(nonce, U256::MAX).unwrap()));
}

#[test]
fn mirror_encode_and_digest_reject_invalid_commands() {
    for invalid in [
        WithdrawalCommand {
            asset: " ".into(),
            ..withdrawal()
        },
        WithdrawalCommand {
            chain: String::new(),
            ..withdrawal()
        },
        WithdrawalCommand {
            receiver: String::new(),
            ..withdrawal()
        },
        WithdrawalCommand {
            raw_amount: U256::ZERO,
            ..withdrawal()
        },
        WithdrawalCommand {
            route_type: 2,
            ..withdrawal()
        },
    ] {
        assert_eq!(
            invalid.encode().unwrap_err().kind,
            sodex_sdk::ErrorKind::InvalidInput
        );
        assert_eq!(
            invalid
                .permit_digest(U256::ONE, U256::ONE)
                .unwrap_err()
                .kind,
            sodex_sdk::ErrorKind::InvalidInput
        );
    }
}

#[cfg(feature = "evm")]
mod counting {
    use alloy::{
        primitives::{Address, B256, ChainId, Signature},
        signers::{Signer, local::PrivateKeySigner},
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    pub(super) struct CountingSigner(pub PrivateKeySigner, pub AtomicUsize);

    #[async_trait::async_trait]
    impl Signer for CountingSigner {
        async fn sign_hash(&self, hash: &B256) -> alloy::signers::Result<Signature> {
            self.1.fetch_add(1, Ordering::Relaxed);
            self.0.sign_hash(hash).await
        }
        fn address(&self) -> Address {
            self.0.address()
        }
        fn chain_id(&self) -> Option<ChainId> {
            self.0.chain_id()
        }
        fn set_chain_id(&mut self, chain: Option<ChainId>) {
            self.0.set_chain_id(chain);
        }
    }
}

#[cfg(feature = "evm")]
#[tokio::test]
async fn mirror_verifies_network_and_digest_before_signing() {
    use alloy::{
        primitives::{Bytes, Signature, address, aliases::U192},
        signers::{Signer, local::PrivateKeySigner},
        sol_types::SolCall,
    };
    use counting::CountingSigner;
    use sodex_sdk::{B256, Error, ErrorKind, NetworkConfig, evm::EvmClient};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use http_body_util::{BodyExt, Full};
    use hyper::{Request, Response, body::Incoming, service::service_fn};
    use hyper_util::rt::TokioIo;
    use serde_json::{Value, json};
    use std::convert::Infallible;
    use tokio::net::TcpListener;

    alloy::sol! {
        function nonces(address owner, uint192 key);
        function hashCallForPermit(address to, string cmdType, bytes cmdData, uint256 nonce, uint256 deadline);
    }

    let command = withdrawal();
    let signer = CountingSigner(
        PrivateKeySigner::from_slice(&[0x38; 32]).unwrap(),
        AtomicUsize::new(0),
    );
    let deadline = U256::from(1_800_000_000);
    let nonce = U256::from(11);
    let digest = command.permit_digest(nonce, deadline).unwrap();
    let wrong_digest = B256::repeat_byte(7);

    // Serve and inspect the actual JSON-RPC requests, including both eth_call payloads.
    let nonce_call = Bytes::from(
        noncesCall {
            owner: signer.address(),
            key: U192::ZERO,
        }
        .abi_encode(),
    );
    let hash_call = Bytes::from(
        hashCallForPermitCall {
            to: address!("441BDb33C7d6DC49f627a42c3d71671D50DC2e94"),
            cmdType: "WithdrawToken".into(),
            cmdData: command.encode().unwrap(),
            nonce,
            deadline,
        }
        .abi_encode(),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let evm =
        |network| EvmClient::new(NetworkConfig::new(network).with_rpc(&url).unwrap()).unwrap();
    let server = tokio::spawn(async move {
        let mut responses = vec![(None, json!(U256::from(Network::Testnet.chain_id())))];
        for rpc_digest in [B256::ZERO, wrong_digest, digest, digest] {
            responses.extend([
                (None, json!(U256::from(Network::Mainnet.chain_id()))),
                (Some(nonce_call.clone()), json!(B256::from(nonce))),
                (Some(hash_call.clone()), json!(rpc_digest)),
            ]);
        }
        for (call, result) in responses {
            let (socket, _) = listener.accept().await.unwrap();
            let handler = service_fn(|request: Request<Incoming>| async {
                let body = request.into_body().collect().await.unwrap().to_bytes();
                let req: Value = serde_json::from_slice(&body).unwrap();
                if let Some(data) = &call {
                    assert_eq!(req["method"], "eth_call");
                    let tx = &req["params"][0];
                    assert_eq!(
                        tx["to"],
                        json!(address!("890B7D142841065E64E5f94a455876e6352A7801"))
                    );
                    assert_eq!(
                        tx.get("input").or_else(|| tx.get("data")),
                        Some(&json!(data))
                    );
                } else {
                    assert_eq!(req["method"], "eth_chainId");
                }
                let reply = json!({"jsonrpc":"2.0","id":req["id"],"result":result});
                Ok::<_, Infallible>(Response::new(Full::new(hyper::body::Bytes::from(
                    reply.to_string(),
                ))))
            });
            hyper::server::conn::http1::Builder::new()
                .keep_alive(false)
                .serve_connection(TokioIo::new(socket), handler)
                .await
                .unwrap();
        }
    });

    let Err(error) = command
        .sign(&evm(Network::Testnet), &signer, deadline)
        .await
    else {
        panic!("signed on testnet")
    };
    assert_eq!(error.kind, ErrorKind::UnsupportedNetwork);
    let mainnet = evm(Network::Mainnet);
    let Err(error) = command.sign(&mainnet, &signer, deadline).await else {
        panic!("signed on mismatched RPC chain")
    };
    assert_eq!(error.kind, ErrorKind::NetworkMismatch);

    for reason in ["zero permit digest", "differs from local digest"] {
        let Err(error) = command
            .sign_with_verifier(&mainnet, &signer, deadline, |_, _, _, _| {
                panic!("verifier called before RPC digest passed verification")
            })
            .await
        else {
            panic!("signed an invalid RPC digest")
        };
        assert_eq!(error.kind, ErrorKind::SigningFailed);
        assert!(error.message.contains(reason));
        assert_eq!(signer.1.load(Ordering::Relaxed), 0);
    }

    let Err(error) = command
        .sign_with_verifier(&mainnet, &signer, deadline, |received, n, d, data| {
            assert_eq!((received, n, d), (digest, nonce, deadline));
            assert_eq!(data, &command.encode().unwrap());
            Err(Error::new(
                ErrorKind::InvalidInput,
                "digest rejected by verifier",
            ))
        })
        .await
    else {
        panic!("signed after verifier rejection")
    };
    assert_eq!(error.kind, ErrorKind::InvalidInput);
    assert_eq!(error.message, "digest rejected by verifier");
    assert_eq!(signer.1.load(Ordering::Relaxed), 0);

    let signed = command.sign(&mainnet, &signer, deadline).await.unwrap();
    assert_eq!(signer.1.load(Ordering::Relaxed), 1);
    assert_eq!(signed.owner, Some(signer.address()));
    assert!(
        serde_json::to_value(&signed)
            .unwrap()
            .get("owner")
            .is_none()
    );
    #[cfg(feature = "http")]
    {
        let mirror = sodex_sdk::mirror::MirrorClient::new(
            NetworkConfig::default().with_gateway(&url).unwrap(),
        )
        .unwrap();
        assert_eq!(
            mirror
                .submit_withdrawal(sodex_sdk::Address::ZERO, &signed)
                .await
                .unwrap_err()
                .kind,
            ErrorKind::InvalidInput
        );
    }
    assert_eq!(signed.cmd_data, command.encode().unwrap());
    assert_eq!(signed.nonce, nonce.to_string());
    assert_eq!(signed.deadline, deadline.to_string());
    let signature = Signature::try_from(signed.signature.as_ref()).unwrap();
    assert_eq!(
        signature.recover_address_from_prehash(&digest).unwrap(),
        signer.address()
    );
    server.await.unwrap();
}

#[cfg(feature = "evm")]
#[tokio::test]
async fn mirror_digest_call_preserves_rpc_revert_details() {
    use alloy::{
        providers::ProviderBuilder, rpc::json_rpc::ErrorPayload, signers::local::PrivateKeySigner,
        transports::mock::Asserter,
    };
    use sodex_sdk::{B256, ErrorKind, NetworkConfig, evm::EvmClient};
    let rpc = Asserter::new();
    rpc.push_success(&U256::from(Network::Mainnet.chain_id()));
    rpc.push_success(&B256::ZERO);
    rpc.push_failure(
        serde_json::from_value::<ErrorPayload>(serde_json::json!({
            "code":3, "message":"execution reverted", "data":"0xdeadbeef"
        }))
        .unwrap(),
    );
    let evm = EvmClient::with_provider(
        NetworkConfig::new(Network::Mainnet),
        ProviderBuilder::new().connect_mocked_client(rpc),
    );
    let key = PrivateKeySigner::from_slice(&[0x38; 32]).unwrap();
    let Err(error) = withdrawal().sign(&evm, &key, U256::ONE).await else {
        panic!("signed after revert")
    };
    assert_eq!(error.kind, ErrorKind::RpcRejected);
    assert_eq!(error.revert_data.as_deref(), Some("0xdeadbeef"));
    assert_eq!(error.rpc_code, Some(3));
    assert!(
        error
            .message
            .starts_with("cannot read Mirror permit digest:")
    );
}

#[cfg(feature = "evm")]
#[test]
fn vault_domain_matches_the_standard_ether_mail_vector() {
    use alloy::primitives::{address, b256};
    use sodex_sdk::{Address, evm::vault::Vault};
    let vault = Vault {
        address: address!("CcCCccccCCCCcCCCCCCcCcCccCcCCCcCcccccccC"),
        asset: Address::ZERO,
    };
    assert_eq!(
        vault.domain_separator("Ether Mail", 1),
        b256!("f2cee375fa42b42143804025fc449deafd50cc031ca257e0b194a650a912090f")
    );
}

#[cfg(feature = "evm")]
#[tokio::test]
async fn relayed_vault_checks_both_domains_before_requesting_any_signature() {
    use alloy::{
        primitives::{Bytes, Signature},
        providers::ProviderBuilder,
        signers::{Signer, local::PrivateKeySigner},
        sol_types::{SolCall, SolValue},
        transports::mock::Asserter,
    };
    use sodex_sdk::{
        Address, B256, ErrorKind, NetworkConfig,
        evm::{
            EvmClient,
            vault::{
                IWealthVault, TrustedVaultDomains, Vault, deposit_digest, eip712_domain_separator,
                permit_digest,
            },
        },
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    let vault = Vault {
        address: Address::repeat_byte(1),
        asset: Address::repeat_byte(2),
    };
    let chain_id = Network::Testnet.chain_id();
    let expected = vault.domain_separator("Vault", chain_id);
    let amount = U256::from(100);
    let deadline = U256::from(12000);
    let referral = B256::repeat_byte(3);
    let signer = counting::CountingSigner(
        PrivateKeySigner::from_slice(&[0x38; 32]).unwrap(),
        AtomicUsize::new(0),
    );
    let owner = signer.address();
    for case in [
        "wrong vault",
        "wrong asset",
        "wrong contract",
        "wrong chain",
        "wrong fields",
        "wrong salt",
        "extensions",
        "vault pin",
        "asset pin",
        "redeem pin",
        "legacy",
        "standard",
    ] {
        signer.1.store(0, Ordering::Relaxed);
        let rpc = Asserter::new();
        let push = |data: Vec<u8>| rpc.push_success(&Bytes::from(data));
        rpc.push_success(&U256::from(chain_id));
        push(vault.asset.abi_encode());
        push("Vault".abi_encode());
        let wrong = B256::repeat_byte(7);
        push(
            if case == "wrong vault" {
                wrong
            } else {
                expected
            }
            .abi_encode(),
        );
        let version = if case == "legacy" { "1" } else { "2" };
        let asset_domain = eip712_domain_separator("Asset", version, chain_id, vault.asset);
        if case == "legacy" {
            push(vec![]);
            push("Asset".abi_encode());
        } else {
            let metadata = (
                alloy::primitives::FixedBytes::from([if case == "wrong fields" {
                    0x1f
                } else {
                    0x0f
                }]),
                "Asset",
                version,
                U256::from(if case == "wrong chain" { 1 } else { chain_id }),
                if case == "wrong contract" {
                    vault.address
                } else {
                    vault.asset
                },
                if case == "wrong salt" {
                    wrong
                } else {
                    B256::ZERO
                },
                if case == "extensions" {
                    vec![U256::ONE]
                } else {
                    vec![]
                },
            );
            push(metadata.abi_encode_params());
        }
        push(
            if case == "wrong asset" {
                wrong
            } else {
                asset_domain
            }
            .abi_encode(),
        );
        let vault_nonce = U256::from(7);
        let asset_nonce = U256::from(19);
        push(vault_nonce.abi_encode());
        push(asset_nonce.abi_encode());
        let evm = EvmClient::with_provider(
            NetworkConfig::new(Network::Testnet),
            ProviderBuilder::new().connect_mocked_client(rpc),
        );
        let result = match case {
            "redeem pin" => {
                vault
                    .relayed_redeem_with_domain(&evm, &signer, amount, deadline, referral, wrong)
                    .await
            }
            "vault pin" | "asset pin" | "standard" => {
                vault
                    .relayed_deposit_with_domains(
                        &evm,
                        &signer,
                        amount,
                        deadline,
                        referral,
                        TrustedVaultDomains {
                            vault: if case == "vault pin" { wrong } else { expected },
                            asset: Some(if case == "asset pin" {
                                wrong
                            } else {
                                asset_domain
                            }),
                        },
                    )
                    .await
            }
            _ => {
                vault
                    .relayed_deposit(&evm, &signer, amount, deadline, referral, true)
                    .await
            }
        };
        if matches!(case, "standard" | "legacy") {
            let call =
                IWealthVault::requestDepositOnBehalfCall::abi_decode(&result.unwrap()).unwrap();
            for (signature, digest) in [
                (
                    call.requestSignature,
                    deposit_digest(expected, owner, amount, vault_nonce, deadline, referral),
                ),
                (
                    call.permitSignature,
                    permit_digest(
                        asset_domain,
                        owner,
                        vault.address,
                        amount,
                        asset_nonce,
                        deadline,
                    ),
                ),
            ] {
                assert_eq!(
                    Signature::try_from(signature.as_ref())
                        .unwrap()
                        .recover_address_from_prehash(&digest)
                        .unwrap(),
                    owner
                );
            }
            assert_eq!(signer.1.load(Ordering::Relaxed), 2);
        } else {
            assert_eq!(result.unwrap_err().kind, ErrorKind::SigningFailed, "{case}");
            assert_eq!(signer.1.load(Ordering::Relaxed), 0, "{case}");
        }
    }
}

#[cfg(feature = "http")]
#[tokio::test]
async fn mirror_withdrawal_classifies_permit_relay_errors_with_the_permit_reference() {
    use http_body_util::Full;
    use hyper::{
        Request, Response,
        body::{Bytes, Incoming},
        service::service_fn,
    };
    use hyper_util::rt::TokioIo;
    use serde_json::json;
    use sodex_sdk::{
        Address, ErrorKind, NetworkConfig,
        mirror::{MirrorClient, SignedWithdrawal},
    };
    use std::convert::Infallible;
    use tokio::net::TcpListener;

    let owner = Address::repeat_byte(9);
    let signed = SignedWithdrawal {
        owner: Some(owner),
        cmd_data: vec![1].into(),
        nonce: "42".into(),
        deadline: "1800000000".into(),
        signature: vec![0; 65].into(),
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mirror = MirrorClient::new(
        NetworkConfig::default()
            .with_gateway(&format!("http://{}", listener.local_addr().unwrap()))
            .unwrap(),
    )
    .unwrap();
    for (message, kind) in [
        (
            "internal error: failed to request",
            ErrorKind::SubmissionUnknown,
        ),
        (
            "internal error: failed to read response body",
            ErrorKind::SubmissionUnknown,
        ),
        (
            "internal error: failed to decode response body",
            ErrorKind::SubmissionUnknown,
        ),
        (
            "internal error: call for permit request failed",
            ErrorKind::SubmissionUnknown,
        ),
        (
            "internal error: call for permit request failed: HTTP status 503",
            ErrorKind::SubmissionUnknown,
        ),
        ("internal error: Post: EOF", ErrorKind::SubmissionUnknown),
        (
            "internal error: connection reset",
            ErrorKind::SubmissionUnknown,
        ),
        ("internal error: i/o timeout", ErrorKind::SubmissionUnknown),
        (
            "internal server error: backend failed",
            ErrorKind::SubmissionUnknown,
        ),
        (
            "internal error: call for permit request failed: invalid signature",
            ErrorKind::BusinessRejected,
        ),
        (
            "internal error: call for permit request failed: nonce 503 already used",
            ErrorKind::BusinessRejected,
        ),
        ("invalid request body: nonce", ErrorKind::BusinessRejected),
    ] {
        let server = async {
            let (socket, _) = listener.accept().await.unwrap();
            let handler = service_fn(|request: Request<Incoming>| async move {
                assert_eq!(
                    request.uri().path(),
                    format!("/api/v1/user/{owner}/evm-withdraw")
                );
                Ok::<_, Infallible>(Response::new(Full::new(Bytes::from(
                    json!({"code":-1,"error":message}).to_string(),
                ))))
            });
            hyper::server::conn::http1::Builder::new()
                .keep_alive(false)
                .serve_connection(TokioIo::new(socket), handler)
                .await
                .unwrap();
        };
        let (_, result) = tokio::join!(server, mirror.submit_withdrawal(owner, &signed));
        let error = result.unwrap_err();
        assert_eq!(error.kind, kind, "{message}");
        assert_eq!(error.reference.unwrap(), format!("{owner}:42"));
    }
}

#[test]
fn transfer_bounds_are_checked_when_preparing_the_route() {
    let mut transfer = Transfer {
        coin: serde_json::from_str(r#"{"id":0,"name":"USDC","precision":4294967295}"#).unwrap(),
        route: TransferRoute::SpotToPerps,
        amount: Decimal::ONE,
        id: i64::MAX as u64,
        from_account_id: i64::MAX as u64,
    };
    for p in [u32::MAX, 29, 19] {
        transfer.coin.precision = p;
        assert!(transfer.prepare(Network::Testnet).is_err());
    }
    transfer.coin.precision = 18;
    assert!(transfer.prepare(Network::Testnet).is_ok());
    transfer.id += 1;
    assert!(transfer.prepare(Network::Testnet).is_err());
    transfer.id = 1;
    transfer.from_account_id += 1;
    assert!(transfer.prepare(Network::Testnet).is_err());
    transfer.route = TransferRoute::PerpsToSpot;
    transfer.id = u64::MAX;
    assert!(transfer.prepare(Network::Testnet).is_ok());
    transfer.from_account_id = 999;
    for route in [TransferRoute::SpotToEvm, TransferRoute::PerpsToSpot] {
        transfer.id = 1;
        transfer.route = route;
        assert!(transfer.prepare(Network::Testnet).is_err());
    }
}
