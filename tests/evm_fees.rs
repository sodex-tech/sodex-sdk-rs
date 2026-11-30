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
    Network, NetworkConfig, U256,
    evm::{ContractCall, EvmClient},
};
use std::{
    convert::Infallible,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use tokio::net::TcpListener;

#[tokio::test]
async fn concurrent_calls_share_nonces_and_use_the_valuechain_tip() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let network = Network::Testnet;
    let rpc = format!("http://{}", listener.local_addr().unwrap());
    let signed = Arc::new(Mutex::new(Vec::new()));
    let chain_checks = Arc::new(AtomicUsize::new(0));
    let checks = chain_checks.clone();
    let captured = signed.clone();
    let server = tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let checks = checks.clone();
            let captured = captured.clone();
            tokio::spawn(async move {
                let handler = service_fn(move |request: Request<Incoming>| {
                    let checks = checks.clone();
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
                                checks.fetch_add(1, Ordering::Relaxed);
                                json!("0x21d45")
                            }
                            "eth_getTransactionCount" => json!("0x0"),
                            "eth_estimateGas" => json!("0x5208"),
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
                                captured.lock().unwrap().push(tx.nonce());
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
                                    json!(sodex_sdk::B256::ZERO)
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

    let config = NetworkConfig::new(network).with_rpc(&rpc).unwrap();
    let client = EvmClient::new(config).unwrap();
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
    server.abort();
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
