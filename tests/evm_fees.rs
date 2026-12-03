#![cfg(feature = "evm")]

use alloy::{
    consensus::{Transaction, TxEnvelope},
    eips::eip2718::Decodable2718,
    network::EthereumWallet,
    primitives::hex,
    signers::{Signer, local::PrivateKeySigner},
};
use http_body_util::{BodyExt, Full};
use hyper::{
    Request, Response,
    body::{Bytes, Incoming},
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use sodex_sdk::{
    Address, B256, ErrorKind, Network, NetworkConfig, U256,
    evm::{ContractCall, EvmClient, FeeCaps, FeeEstimate, PendingTransaction},
};
use std::{
    convert::Infallible,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use tokio::net::TcpListener;

type PausedDispatch = (PendingTransaction, tokio::sync::oneshot::Sender<()>);

struct Rpc {
    signed: Mutex<Vec<u64>>,
    chain_checks: AtomicUsize,
    nonce_reads: AtomicUsize,
    pending_nonce: AtomicUsize,
    pause: tokio::sync::mpsc::UnboundedSender<PausedDispatch>,
    estimated: tokio::sync::Notify,
}

async fn test_rpc() -> (
    EvmClient,
    Arc<Rpc>,
    tokio::sync::mpsc::UnboundedReceiver<PausedDispatch>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let rpc = format!("http://{}", listener.local_addr().unwrap());
    let config = NetworkConfig::new(Network::Testnet).with_rpc(&rpc).unwrap();
    let client = EvmClient::new(config).unwrap();
    let (pause, paused) = tokio::sync::mpsc::unbounded_channel();
    let state = Arc::new(Rpc {
        signed: Default::default(),
        chain_checks: Default::default(),
        nonce_reads: Default::default(),
        pending_nonce: Default::default(),
        pause,
        estimated: Default::default(),
    });
    let captured = state.clone();
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let captured = captured.clone();
            tokio::spawn(async move {
                let handler = service_fn(move |request: Request<Incoming>| {
                    let captured = captured.clone();
                    async move {
                        let body = request.into_body().collect().await.unwrap().to_bytes();
                        let request: Value = serde_json::from_slice(&body).unwrap();
                        let method = request["method"].as_str().unwrap();
                        if method == "eth_call"
                            || (method == "eth_estimateGas"
                                && request["params"][0]["value"] == "0xff")
                        {
                            let response = json!({"jsonrpc":"2.0","id":request["id"],"error":{"code":3,"message":"execution reverted: paused","data":"0xdeadbeef"}});
                            let mut response =
                                Response::new(Full::new(Bytes::from(response.to_string())));
                            if method == "eth_call" {
                                *response.status_mut() = hyper::StatusCode::BAD_REQUEST;
                            }
                            return Ok::<_, Infallible>(response);
                        }
                        if method == "eth_getBalance" {
                            let body = json!({"jsonrpc":"2.0","id":request["id"],"error":{"code":-32602,"message":"invalid params"}});
                            return Ok(Response::new(Full::new(Bytes::from(body.to_string()))));
                        }
                        let result = match request["method"].as_str().unwrap() {
                            "eth_chainId" => {
                                captured.chain_checks.fetch_add(1, Ordering::Relaxed);
                                json!("0x21d45")
                            }
                            "eth_getTransactionCount" => {
                                captured.nonce_reads.fetch_add(1, Ordering::Relaxed);
                                json!(format!(
                                    "{:#x}",
                                    captured.pending_nonce.load(Ordering::Relaxed)
                                ))
                            }
                            "eth_estimateGas" => {
                                if request["params"][0]["value"] == "0x6" {
                                    captured.estimated.notify_one();
                                }
                                json!("0x5208")
                            }
                            "eth_maxPriorityFeePerGas" => json!("0xf4240"),
                            // Empty blocks make Alloy's default estimator select a 1 wei tip.
                            "eth_feeHistory" => json!({
                                "oldestBlock":"0x1",
                                "baseFeePerGas":["0xf4240","0xf4240"],
                                "gasUsedRatio":[0.0],
                                "reward":[["0x0"]]
                            }),
                            "eth_sendRawTransaction" => {
                                let bytes =
                                    hex::decode(request["params"][0].as_str().unwrap()).unwrap();
                                let tx = TxEnvelope::decode_2718(&mut bytes.as_slice()).unwrap();
                                assert_eq!(tx.chain_id(), Some(Network::Testnet.chain_id()));
                                assert_eq!(tx.max_priority_fee_per_gas(), Some(1_000_000));
                                assert_eq!(tx.max_fee_per_gas(), 3_000_000);
                                captured.signed.lock().unwrap().push(tx.nonce());
                                if tx.value() == U256::from(5) {
                                    use alloy::consensus::transaction::SignerRecoverable;
                                    let (resume, wait) = tokio::sync::oneshot::channel();
                                    captured
                                        .pause
                                        .send((
                                            PendingTransaction {
                                                sender: tx.recover_signer().unwrap(),
                                                nonce: tx.nonce(),
                                                hash: *tx.tx_hash(),
                                            },
                                            resume,
                                        ))
                                        .unwrap();
                                    let _ = wait.await;
                                }
                                if matches!(tx.value().to::<u64>(), 3 | 4) {
                                    let reason = if tx.value() == U256::from(3) {
                                        "insufficient funds for gas * price + value"
                                    } else {
                                        "already known"
                                    };
                                    let body = json!({"jsonrpc":"2.0","id":request["id"],"error":{"code":-32000,"message":reason}});
                                    return Ok(Response::new(Full::new(Bytes::from(
                                        body.to_string(),
                                    ))));
                                }
                                if tx.value() == U256::from(2) {
                                    json!(B256::ZERO)
                                } else {
                                    json!(tx.tx_hash())
                                }
                            }
                            method => panic!("unexpected RPC method: {method}"),
                        };
                        let response = json!({"jsonrpc":"2.0","id":request["id"],"result":result});
                        Ok::<_, Infallible>(Response::new(Full::new(Bytes::from(
                            response.to_string(),
                        ))))
                    }
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(socket), handler)
                    .await;
            });
        }
    });

    (client, state, paused)
}

#[tokio::test]
async fn concurrent_calls_share_nonces_and_use_the_valuechain_tip() {
    let (client, state, _paused) = test_rpc().await;
    let signed = &state.signed;
    let chain_checks = &state.chain_checks;
    let signer = PrivateKeySigner::from_slice(&[0x38; 32]).unwrap();
    let owner = signer.address();
    let call = ContractCall {
        from: Some(owner),
        to: owner,
        data: Default::default(),
        value: U256::ZERO,
    };
    let wrong_chain_wallet = EthereumWallet::from(signer.clone().with_chain_id(Some(1)));
    let wallet = EthereumWallet::from(signer);
    let invalid = ContractCall {
        value: U256::from(255),
        ..call.clone()
    };
    for error in [
        client.call(&invalid).await.unwrap_err(),
        client.estimate_gas(&invalid).await.unwrap_err(),
        client
            .send_call(&invalid, wallet.clone())
            .await
            .unwrap_err(),
    ] {
        assert_eq!(error.kind, sodex_sdk::ErrorKind::RpcRejected);
        assert_eq!(error.rpc_code, Some(3));
        assert_eq!(error.revert_data.as_deref(), Some("0xdeadbeef"));
        assert!(error.message.contains("paused"));
    }
    use sodex_sdk::evm::AlloyProvider;
    let rpc = sodex_sdk::Error::from(client.provider().get_balance(owner).await.unwrap_err());
    assert_eq!(rpc.kind, sodex_sdk::ErrorKind::RpcRejected);
    assert_eq!(rpc.rpc_code, Some(-32602));
    assert!(rpc.revert_data.is_none());

    // This signer exists and fails only when signing the populated request.
    let failed = client
        .send_call(&call, wrong_chain_wallet)
        .await
        .unwrap_err();
    assert_eq!(failed.kind, sodex_sdk::ErrorKind::SigningFailed);
    assert!(signed.lock().unwrap().is_empty());
    let checks_before = chain_checks.load(Ordering::Relaxed);
    let clone = client.clone();
    let other = ContractCall {
        from: None,
        value: U256::from(1),
        ..call.clone()
    };
    let (first, second) = tokio::join!(
        client.send_call(&call, wallet.clone()),
        clone.send_call(&other, wallet.clone())
    );
    assert_ne!(first.unwrap(), second.unwrap());
    assert_eq!(chain_checks.load(Ordering::Relaxed) - checks_before, 2);
    let mut concurrent = signed.lock().unwrap().clone();
    concurrent.sort_unstable();
    assert_eq!(concurrent, [0, 1]);
    let ambiguous = ContractCall {
        value: U256::from(2),
        ..call.clone()
    };
    let error = client
        .send_call(&ambiguous, wallet.clone())
        .await
        .unwrap_err();
    assert_eq!(error.kind, sodex_sdk::ErrorKind::SubmissionUnknown);
    assert!(error.reference.is_some());
    for (value, kind) in [
        (3, sodex_sdk::ErrorKind::RpcRejected),
        (4, sodex_sdk::ErrorKind::SubmissionUnknown),
    ] {
        let tx = ContractCall {
            value: U256::from(value),
            ..call.clone()
        };
        let e = client.send_call(&tx, wallet.clone()).await.unwrap_err();
        assert_eq!(e.kind, kind);
        assert_eq!(e.rpc_code, Some(-32000));
        assert!(e.reference.is_some());
    }
    client.send_call(&call, wallet).await.unwrap();
    let mut nonces = signed.lock().unwrap().clone();
    nonces.sort_unstable();
    assert_eq!(nonces, [0, 1, 2, 3, 3, 4]);
    let second_signer = PrivateKeySigner::from_slice(&[0x39; 32]).unwrap();
    client
        .send_call(&other, EthereumWallet::from(second_signer))
        .await
        .unwrap();
    assert_eq!(signed.lock().unwrap().last(), Some(&0));
}

#[tokio::test]
async fn unavailable_rpc_is_a_connection_failure() {
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", socket.local_addr().unwrap());
    drop(socket);
    let client =
        EvmClient::new(NetworkConfig::new(Network::Testnet).with_rpc(&url).unwrap()).unwrap();
    let error = client.check_chain_id().await.unwrap_err();
    assert_eq!(error.kind, sodex_sdk::ErrorKind::ConnectionFailed);
    assert_eq!(error.rpc_code, None);
}

fn transfer_call(from: Address, value: u64) -> ContractCall {
    ContractCall {
        from: Some(from),
        to: from,
        data: Default::default(),
        value: U256::from(value),
    }
}

fn raw_transaction(signer: &PrivateKeySigner, nonce: u64, value: u64) -> Vec<u8> {
    use alloy::{
        consensus::{SignableTransaction, TxEip1559},
        eips::eip2718::Encodable2718,
        signers::SignerSync,
    };
    let tx = TxEip1559 {
        chain_id: Network::Testnet.chain_id(),
        nonce,
        value: U256::from(value),
        to: signer.address().into(),
        gas_limit: 21000,
        max_fee_per_gas: 3_000_000,
        max_priority_fee_per_gas: 1_000_000,
        ..Default::default()
    };
    let sig = signer.sign_hash_sync(&tx.signature_hash()).unwrap();
    TxEnvelope::from(tx.into_signed(sig)).encoded_2718()
}

#[tokio::test]
async fn raw_broadcasts_coordinate_gaps_replacements_and_rejections_with_calls() {
    let (client, rpc, mut paused) = test_rpc().await;
    let signer = PrivateKeySigner::from_slice(&[0x38; 32]).unwrap();
    let owner = signer.address();
    let wallet = EthereumWallet::from(signer.clone());
    let call = transfer_call(owner, 0);
    let raw = raw_transaction(&signer, 8, 5);
    let broadcast = tokio::spawn({
        let client = client.clone();
        async move { client.broadcast(&raw).await }
    });
    let (attempt, resume) = paused.recv().await.unwrap();
    let concurrent = tokio::spawn({
        let client = client.clone();
        let wallet = wallet.clone();
        async move { client.send_call(&transfer_call(owner, 6), wallet).await }
    });
    rpc.estimated.notified().await;
    assert_eq!(client.evict_idle_senders().await, 0);
    resume.send(()).unwrap();
    assert_eq!(broadcast.await.unwrap().unwrap(), attempt.hash);
    concurrent.await.unwrap().unwrap();

    client
        .broadcast(&raw_transaction(&signer, 8, 1))
        .await
        .unwrap();
    for nonce in [30, 10] {
        let error = client
            .broadcast(&raw_transaction(&signer, nonce, 3))
            .await
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::RpcRejected);
    }
    client.send_call(&call, wallet.clone()).await.unwrap();
    assert_eq!(rpc.nonce_reads.load(Ordering::Relaxed), 1);
    let ambiguous = client
        .broadcast(&raw_transaction(&signer, 14, 4))
        .await
        .unwrap_err();
    assert_eq!(ambiguous.kind, ErrorKind::SubmissionUnknown);
    client.send_call(&call, wallet).await.unwrap();
    assert_eq!(*rpc.signed.lock().unwrap(), [8, 9, 8, 30, 10, 10, 14, 15]);
    let pending = client.pending_transactions(owner).await;
    assert_eq!(pending.len(), 6);
    assert!(
        pending
            .iter()
            .any(|tx| Some(tx.hash.to_string()) == ambiguous.reference)
    );
}

#[tokio::test]
async fn cancelled_dispatch_is_recoverable_and_pins_the_nonce_until_reconciled() {
    let (client, rpc, mut paused) = test_rpc().await;
    let signer = PrivateKeySigner::from_slice(&[0x38; 32]).unwrap();
    let owner = signer.address();
    let wallet = EthereumWallet::from(signer);
    let sending = tokio::spawn({
        let client = client.clone();
        let wallet = wallet.clone();
        async move { client.send_call(&transfer_call(owner, 5), wallet).await }
    });
    let (attempt, resume) = paused.recv().await.unwrap();
    sending.abort();
    assert!(sending.await.unwrap_err().is_cancelled());
    let _ = resume.send(());
    assert_eq!(attempt.sender, owner);
    assert_eq!(attempt.nonce, 0);
    assert_eq!(client.pending_transactions(owner).await, [attempt]);
    assert_eq!(client.evict_idle_senders().await, 0);
    let hash = client
        .send_call(&transfer_call(owner, 0), wallet)
        .await
        .unwrap();
    let next = PendingTransaction {
        sender: owner,
        nonce: 1,
        hash,
    };
    assert!(client.pending_transactions(owner).await.contains(&next));
    client.acknowledge_transaction(owner, hash).await;
    assert_eq!(client.evict_idle_senders().await, 0);
    client.acknowledge_transaction(owner, attempt.hash).await;
    rpc.pending_nonce.store(2, Ordering::Relaxed);
    assert_eq!(client.evict_idle_senders().await, 1);
    assert!(client.pending_transactions(owner).await.is_empty());
    assert_eq!(client.evict_idle_senders().await, 0);
}

#[tokio::test]
async fn preparing_reserves_the_nonce_without_dispatch() {
    let (client, rpc, _) = test_rpc().await;
    let signer = PrivateKeySigner::from_slice(&[0x38; 32]).unwrap();
    let owner = signer.address();
    let wallet = EthereumWallet::from(signer);
    let call = transfer_call(owner, 0);
    let signed = client
        .prepare_signed_call(wallet.clone(), owner, &call, FeeCaps::default())
        .await
        .unwrap();
    assert_eq!(signed.preview.nonce, 0);
    assert_eq!(signed.preview.from, owner);
    assert!(rpc.signed.lock().unwrap().is_empty());
    assert_eq!(client.evict_idle_senders().await, 0);
    client.send_call(&call, wallet.clone()).await.unwrap();
    assert_eq!(
        client.broadcast(&signed.bytes).await.unwrap(),
        signed.preview.hash
    );
    client.send_call(&call, wallet).await.unwrap();
    assert_eq!(*rpc.signed.lock().unwrap(), [1, 0, 2]);
    rpc.pending_nonce.store(3, Ordering::Relaxed);
    for tx in client.pending_transactions(owner).await {
        client.acknowledge_transaction(owner, tx.hash).await;
    }
    assert_eq!(client.evict_idle_senders().await, 1);
}

#[tokio::test]
async fn fee_caps_are_checked_before_reserving_or_signing() {
    use alloy::{consensus::SignableTransaction, network::TxSigner, primitives::Signature};
    struct CountingSigner(PrivateKeySigner, Arc<AtomicUsize>);
    #[async_trait::async_trait]
    impl TxSigner<Signature> for CountingSigner {
        fn address(&self) -> Address {
            self.0.address()
        }
        async fn sign_transaction(
            &self,
            tx: &mut dyn SignableTransaction<Signature>,
        ) -> alloy::signers::Result<Signature> {
            self.1.fetch_add(1, Ordering::Relaxed);
            self.0.sign_transaction(tx).await
        }
    }
    let (client, rpc, _) = test_rpc().await;
    let signer = PrivateKeySigner::from_slice(&[0x38; 32]).unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let owner = signer.address();
    let wallet = EthereumWallet::new(CountingSigner(signer, count.clone()));
    let call = transfer_call(owner, 0);
    let fees = client.estimate_call_fees(owner, &call).await.unwrap();
    assert_eq!(
        fees,
        FeeEstimate {
            gas_limit: 21_000,
            max_fee_per_gas: 3_000_000,
            max_priority_fee_per_gas: 1_000_000,
            max_total_fee: 63_000_000_000,
        }
    );
    for cap in [
        FeeCaps::default().with_max_fee_per_gas(fees.max_fee_per_gas - 1),
        FeeCaps::default().with_max_priority_fee_per_gas(fees.max_priority_fee_per_gas - 1),
        FeeCaps::default().with_max_total_fee(fees.max_total_fee - 1),
    ] {
        let error = client
            .send_call_with_caps(wallet.clone(), owner, &call, cap)
            .await
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::InvalidInput);
        assert!(error.message.contains("exceeds cap"));
    }
    assert_eq!(rpc.nonce_reads.load(Ordering::Relaxed), 0);
    assert_eq!(count.load(Ordering::Relaxed), 0);
    client
        .send_call_with_caps(
            wallet,
            owner,
            &call,
            FeeCaps::default().with_max_total_fee(fees.max_total_fee),
        )
        .await
        .unwrap();
    assert_eq!(count.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn only_unbroadcast_or_explicitly_rejected_low_reservations_are_reused() {
    for (value, expected_next) in [(0, 0), (1, 0), (3, 0), (4, 2)] {
        let (client, rpc, _) = test_rpc().await;
        let signer = PrivateKeySigner::from_slice(&[0x38; 32]).unwrap();
        let sender = signer.address();
        let wallet = EthereumWallet::from(signer);
        let call = transfer_call(sender, 0);
        let reserved = client
            .prepare_signed_call(
                wallet.clone(),
                sender,
                &transfer_call(sender, value),
                FeeCaps::default(),
            )
            .await
            .unwrap();
        assert_eq!(reserved.preview.nonce, 0);
        client.send_call(&call, wallet.clone()).await.unwrap();
        assert_eq!(*rpc.signed.lock().unwrap(), [1]);
        match value {
            0 => assert!(
                client
                    .discard_reservation(sender, reserved.preview.hash)
                    .await
            ),
            1 => {
                client
                    .acknowledge_transaction(sender, reserved.preview.hash)
                    .await
            }
            _ => {
                let err = client.broadcast(&reserved.bytes).await.unwrap_err();
                assert_eq!(
                    err.kind,
                    if value == 3 {
                        ErrorKind::RpcRejected
                    } else {
                        ErrorKind::SubmissionUnknown
                    }
                );
            }
        }
        assert!(
            !client
                .discard_reservation(sender, reserved.preview.hash)
                .await
        );
        client.send_call(&call, wallet).await.unwrap();
        assert_eq!(rpc.signed.lock().unwrap().last(), Some(&expected_next));
    }
}

#[tokio::test]
async fn idle_floor_survives_until_the_rpc_pending_count_catches_up() {
    let (client, rpc, _) = test_rpc().await;
    let signer = PrivateKeySigner::from_slice(&[0x38; 32]).unwrap();
    let sender = signer.address();
    let wallet = EthereumWallet::from(signer);
    for nonce in 0..2 {
        let hash = client
            .send_call(&transfer_call(sender, 0), wallet.clone())
            .await
            .unwrap();
        assert_eq!(rpc.signed.lock().unwrap().last(), Some(&nonce));
        client.acknowledge_transaction(sender, hash).await;
        assert_eq!(client.evict_idle_senders().await, 0);
    }
    rpc.pending_nonce.store(2, Ordering::Relaxed);
    assert_eq!(client.evict_idle_senders().await, 1);
    assert_eq!(client.evict_idle_senders().await, 0);
}

#[tokio::test]
async fn extreme_rpc_fees_fail_before_signing() {
    use alloy::{providers::ProviderBuilder, transports::mock::Asserter};
    let signer = PrivateKeySigner::from_slice(&[0x38; 32]).unwrap();
    let sender = signer.address();
    let wallet = EthereumWallet::from(signer);
    let max = format!("{:#x}", u128::MAX);
    for (base, reward, tip) in [
        (max.as_str(), "0x1", "0x1"),
        ("0x1", &max, "0x1"),
        ("0x1", "0x1", &max),
    ] {
        for send in [false, true] {
            let rpc = Asserter::new();
            rpc.push_success(&"0x21d45");
            rpc.push_success(&json!({
                "oldestBlock":"0x1", "baseFeePerGas":[base,base,base],
                "gasUsedRatio":[0.5,0.5], "reward":[[reward],[reward]]
            }));
            rpc.push_success(&tip);
            let client = EvmClient::with_provider(
                NetworkConfig::new(Network::Testnet),
                ProviderBuilder::new().connect_mocked_client(rpc),
            );
            let call = transfer_call(sender, 0);
            let error = if send {
                client
                    .send_call_with_caps(wallet.clone(), sender, &call, FeeCaps::default())
                    .await
                    .unwrap_err()
            } else {
                client.estimate_call_fees(sender, &call).await.unwrap_err()
            };
            assert_eq!(error.kind, ErrorKind::InvalidInput);
        }
    }
}

#[tokio::test]
async fn http_rpc_rejects_responses_above_the_configured_limit() {
    let (normal, rpc, _) = test_rpc().await;
    let config = normal.config().clone().with_max_response_bytes(16).unwrap();
    let limited = EvmClient::with_http_client(config, reqwest::Client::new());
    assert_eq!(
        normal.check_chain_id().await.unwrap(),
        Network::Testnet.chain_id()
    );
    assert_eq!(
        limited.check_chain_id().await.unwrap_err().kind,
        ErrorKind::DecodeFailed
    );
    assert_eq!(rpc.chain_checks.load(Ordering::Relaxed), 2);
}

#[tokio::test]
async fn rejected_raw_transactions_can_fill_holes_but_cannot_reopen_acknowledged_nonces() {
    let (client, rpc, _) = test_rpc().await;
    let signer = PrivateKeySigner::from_slice(&[0x38; 32]).unwrap();
    let sender = signer.address();
    for nonce in [6, 4, 5] {
        let hash = client
            .broadcast(&raw_transaction(&signer, nonce, 0))
            .await
            .unwrap();
        client.acknowledge_transaction(sender, hash).await;
    }
    for nonce in [6, 4, 5, 3, 1] {
        let error = client
            .broadcast(&raw_transaction(&signer, nonce, 3))
            .await
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::RpcRejected);
    }
    let wallet = EthereumWallet::from(signer);
    let call = transfer_call(sender, 0);
    let prepared = client
        .prepare_signed_call(wallet.clone(), sender, &call, FeeCaps::default())
        .await
        .unwrap();
    assert_eq!(prepared.preview.nonce, 1);
    for expected in [3, 7] {
        client.send_call(&call, wallet.clone()).await.unwrap();
        assert_eq!(rpc.signed.lock().unwrap().last(), Some(&expected));
    }
}

#[tokio::test]
async fn missing_fee_history_uses_the_latest_blocks_base_fee() {
    use alloy::{providers::ProviderBuilder, rpc::types::Block, transports::mock::Asserter};
    let sender = Address::repeat_byte(1);
    for unsupported in [true, false] {
        let rpc = Asserter::new();
        rpc.push_success(&"0x21d45");
        if unsupported {
            rpc.push_failure(
                serde_json::from_value(json!({"code":-32601, "message":"method not found"}))
                    .unwrap(),
            );
        } else {
            rpc.push_success(&json!({"oldestBlock":"0x0","gasUsedRatio":[],"baseFeePerGas":[]}));
        }
        let mut block = Block::<B256>::default();
        block.header.inner.base_fee_per_gas = Some(30);
        rpc.push_success(&block);
        rpc.push_success(&"0x5");
        rpc.push_success(&"0x5208");
        let client = EvmClient::with_provider(
            NetworkConfig::new(Network::Testnet),
            ProviderBuilder::new().connect_mocked_client(rpc),
        );
        let fee = client
            .estimate_call_fees(sender, &transfer_call(sender, 0))
            .await
            .unwrap();
        assert_eq!((fee.max_fee_per_gas, fee.max_priority_fee_per_gas), (65, 5));
    }
}
