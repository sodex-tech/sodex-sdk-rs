#![cfg(feature = "http")]

use alloy::{
    primitives::{ChainId, Signature},
    signers::{self, local::PrivateKeySigner},
};
use http_body_util::{BodyExt, Full};
use hyper::{
    Method, Request, Response, StatusCode,
    body::{Bytes, Incoming},
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use sodex_sdk::{
    Address, B256, ErrorKind, Market, Network, NetworkConfig,
    trading::{
        HistoryQuery, TradingClient,
        signing::{
            CancelRequest, OrderKind, OrderReference, OrderRequest, Side, Signer, TimeInForce,
        },
        types::Symbol,
    },
};
use std::{
    convert::Infallible,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::net::TcpListener;

struct ExternalSigner {
    key: PrivateKeySigner,
    signings: AtomicUsize,
}

#[async_trait::async_trait]
impl Signer for ExternalSigner {
    async fn sign_hash(&self, hash: &B256) -> signers::Result<Signature> {
        self.signings.fetch_add(1, Ordering::SeqCst);
        self.key.sign_hash(hash).await
    }

    fn address(&self) -> Address {
        self.key.address()
    }

    fn chain_id(&self) -> Option<ChainId> {
        self.key.chain_id()
    }

    fn set_chain_id(&mut self, chain_id: Option<ChainId>) {
        self.key.set_chain_id(chain_id);
    }
}

#[derive(Default)]
struct Gateway {
    serve_symbols: bool,
    requests: Mutex<Vec<(Method, String, String)>>,
    state: AtomicUsize,
    order_signatures: Mutex<Vec<(u64, String)>>,
}

impl Gateway {
    async fn response(&self, request: Request<Incoming>) -> Response<Full<Bytes>> {
        let (parts, body) = request.into_parts();
        let raw = body.collect().await.unwrap().to_bytes();
        let raw = String::from_utf8(raw.to_vec()).unwrap();
        let path = parts.uri.path();
        let method = parts.method;
        self.requests
            .lock()
            .unwrap()
            .push((method.clone(), path.into(), raw.clone()));
        let symbol = "BTC-USD";
        let client_id = "life-cycle-1";
        let order = |status| {
            json!({
                "symbol":symbol,"orderID":101,"clOrdID":client_id,"side":"BUY",
                "type":"LIMIT","timeInForce":"GTC","price":"10000","origQty":"0.001",
                "status":status,"executedQty":"0","executedValue":"0","marginFrozen":"0",
                "createdAt":1,"updatedAt":2,"positionSide":"BOTH","reduceOnly":false,
                "attachedOrderIDs":[201,202]
            })
        };

        let data = match method {
            Method::POST => {
                assert!(
                    parts
                        .headers
                        .get("x-api-sign")
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .starts_with("0x01")
                );
                self.order_signatures.lock().unwrap().push((
                    parts.headers["x-api-nonce"]
                        .to_str()
                        .unwrap()
                        .parse()
                        .unwrap(),
                    parts.headers["x-api-sign"].to_str().unwrap().to_owned(),
                ));
                assert_eq!(parts.headers["x-api-key"], "demo-key");
                if path.ends_with("/modify") {
                    return Response::new(Full::new(Bytes::from_static(
                        br#"{"code":0,"data":{"code":0,"clOrdID":"life-cycle-1","orderID":999}}"#,
                    )));
                }
                if raw.contains("partial-ok") {
                    return Response::new(Full::new(Bytes::from(
                        json!({
                            "code": 0,
                            "data": [
                                {"code":-1,"clOrdID":"partial-reject","error":"risk rule"},
                                {"code":0,"clOrdID":"partial-ok","orderID":110}
                            ]
                        })
                        .to_string(),
                    )));
                }
                if raw.contains("submit-timeout") {
                    let response = json!({"code":-1,"error":"internal server error: context deadline exceeded"});
                    return Response::new(Full::new(Bytes::from(response.to_string())));
                }
                if raw.contains("submit-limited") {
                    return too_many_requests(json!({
                        "code":-1,"error":"Too many requests. Please try again later."
                    }));
                }
                if raw.contains("will-timeout") {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    json!([{"code":0,"orderID":102,"clOrdID":"will-timeout"}])
                } else if raw.contains("will-reject") {
                    json!([{"code":-1,"error":"risk rule","clOrdID":"will-reject"}])
                } else {
                    self.state.store(1, Ordering::SeqCst);
                    json!([{"code":0,"orderID":101,"clOrdID":client_id}])
                }
            }
            Method::DELETE => {
                if raw.contains("whole-failure") {
                    return Response::new(Full::new(Bytes::from_static(
                        br#"{"code":-1,"error":"account not found"}"#,
                    )));
                } else if raw.contains("in-sequence") {
                    json!([{"code":0,"orderID":101},{"code":-1,"error":"order not found"}])
                } else if raw.contains("id-only-batch") {
                    json!([{"code":0,"orderID":101},{"code":0,"orderID":123}])
                } else if raw.contains("conflicting-batch") {
                    json!([{"code":0,"orderID":101},{"code":0,"clOrdID":"different"}])
                } else if raw.contains("short-verified") {
                    json!([{"code":0,"clOrdID":"short-verified"}])
                } else if raw.contains("id-only-single") {
                    json!([{"code":0,"orderID":123}])
                } else if raw.contains("no-echo-single") {
                    json!([{"code":0}])
                } else if raw.contains("conflicting-single") {
                    json!([{"code":0,"clOrdID":"different"}])
                } else if raw.contains("failed-batch") {
                    json!([{"code":-1,"orderID":102},{"code":-1,"clOrdID":"different"}])
                } else if raw.contains("failed-single") {
                    json!([{"code":-1,"clOrdID":"different"}])
                } else if raw.contains("short-cancel") {
                    json!([{"code":-1,"error":"order not found"}])
                } else if raw.contains("mixed-conflict") {
                    json!([{"code":-1,"error":"order not found"},{"code":0,"orderID":101}])
                } else if raw.contains("reordered-cancel") {
                    json!([{"code":0,"clOrdID":"reordered-cancel"},{"code":0,"orderID":101}])
                } else {
                    self.state.store(2, Ordering::SeqCst);
                    json!([{"code":0,"orderID":101,"clOrdID":client_id}])
                }
            }
            Method::GET if path.ends_with("/markets/tickers") => {
                return Response::new(Full::new(Bytes::from_static(
                    br#"{"code":-1,"error":"internal server error: service unavailable"}"#,
                )));
            }
            Method::GET if self.serve_symbols && path.ends_with("/markets/symbols") => {
                let btc: Value =
                    serde_json::from_str(include_str!("fixtures/symbol.json")).unwrap();
                let mut eth = btc.clone();
                eth["id"] = json!(2);
                eth["name"] = json!("ETH-USD");
                json!([btc, eth])
            }
            Method::GET if path.ends_with("/markets/symbols") => {
                return too_many_requests(json!({
                    "code":429,"error":"Rate limit exceeded","data":{"retryAfter":4}
                }));
            }
            Method::GET
                if self.serve_symbols
                    && parts
                        .uri
                        .query()
                        .is_some_and(|q| q.split('&').any(|field| field == "accountID=555")) =>
            {
                assert!(
                    parts
                        .uri
                        .query()
                        .unwrap()
                        .split('&')
                        .any(|field| field == "symbol=BTC-USD")
                );
                match path.rsplit('/').next().unwrap() {
                    "orders" => json!({"blockTime":2,"blockHeight":1,"orders":null}),
                    "history" => json!([order("FILLED")]),
                    _ => panic!("unexpected account lookup"),
                }
            }
            Method::GET if path.ends_with("/orders/history") => {
                if self.state.load(Ordering::SeqCst) == 2 {
                    json!([order("CANCELED")])
                } else {
                    json!([])
                }
            }
            Method::GET if path.ends_with("/orders") => {
                let orders = if self.state.load(Ordering::SeqCst) == 1 {
                    json!([order("NEW")])
                } else {
                    json!([])
                };
                json!({"blockTime":2,"blockHeight":1,"orders":orders})
            }
            _ => panic!("unexpected mock request"),
        };
        Response::new(Full::new(Bytes::from(
            json!({"code":0,"data":data}).to_string(),
        )))
    }
}

fn too_many_requests(body: Value) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::from(body.to_string())));
    *response.status_mut() = StatusCode::TOO_MANY_REQUESTS;
    response
}

#[tokio::test]
async fn submission_receipts_must_identify_the_requested_action() {
    use sodex_sdk::trading::{
        advanced::{AdvancedAction, Dca, ModifyStop, StrategyCancel},
        transfer::{Transfer, TransferCoin, TransferRoute},
    };
    let network = Network::Testnet;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = NetworkConfig::new(network)
        .with_gateway(&format!("http://{}", listener.local_addr().unwrap()))
        .unwrap();
    let client = TradingClient::new(config).unwrap();
    let signer = PrivateKeySigner::from_slice(&[0x31; 32]).unwrap();
    let symbol: Symbol = serde_json::from_str(include_str!("fixtures/symbol.json")).unwrap();
    let order = OrderRequest {
        account_id: 42,
        client_order_id: "place".into(),
        side: Side::Buy,
        order: OrderKind::MarketQuantity {
            quantity: "0.001".parse().unwrap(),
        },
        reduce_only: false,
    };
    let cancel = CancelRequest {
        account_id: 42,
        cancel_id: Some("cancel".into()),
        target: OrderReference::Id(21),
    }
    .prepare(network, Market::Spot, &symbol)
    .unwrap();
    let target = StrategyCancel {
        account_id: 42,
        symbol_id: 1,
        order_id: 21,
    };
    let stop = ModifyStop {
        account_id: 42,
        symbol_id: 1,
        order_id: Some(21),
        cl_ord_id: None,
        price: None,
        quantity: None,
        stop_price: Some(100.into()),
    };
    let modify_client = AdvancedAction::ModifyStop(ModifyStop {
        order_id: None,
        cl_ord_id: Some("21".into()),
        ..stop.clone()
    })
    .prepare(network, Market::Perps)
    .unwrap();
    let modify = AdvancedAction::ModifyStop(stop)
        .prepare(network, Market::Perps)
        .unwrap();
    let transfer = Transfer {
        id: 321,
        from_account_id: 42,
        coin: TransferCoin {
            id: 0,
            name: "vUSDC".into(),
            precision: 6,
        },
        amount: 1.into(),
        route: TransferRoute::PerpsToSpot,
    }
    .prepare(network)
    .unwrap();
    let dca: Dca = serde_json::from_str(
        r#"{"accountID":42,"symbolID":7,"side":2,"amount":"100","schedule":{"kind":"interval","hour":4},"randomize":false,"immediate":true}"#,
    )
    .unwrap();
    let cases = [
        (
            order.prepare(network, Market::Perps, &symbol).unwrap(),
            json!([{"code":0,"clOrdID":"other","orderID":21}]),
            false,
        ),
        (
            order.prepare(network, Market::Spot, &symbol).unwrap(),
            json!([{"code":0,"orderID":21}]),
            false,
        ),
        (
            cancel.clone(),
            json!([{"code":0,"clOrdID":"other","orderID":21}]),
            false,
        ),
        (
            cancel.clone(),
            json!([{"code":0,"clOrdID":"cancel","orderID":22}]),
            false,
        ),
        (
            cancel,
            json!([{"code":0,"clOrdID":"cancel","orderID":21}]),
            true,
        ),
        (
            AdvancedAction::StartDca(dca)
                .prepare(network, Market::Spot)
                .unwrap(),
            json!({"code":0,"orderID":21}),
            true,
        ),
        (
            AdvancedAction::CancelDca(target.clone())
                .prepare(network, Market::Spot)
                .unwrap(),
            json!({"code":0,"orderID":21}),
            true,
        ),
        (
            AdvancedAction::CancelDca(target.clone())
                .prepare(network, Market::Spot)
                .unwrap(),
            json!({"code":0,"orderID":22}),
            false,
        ),
        (
            AdvancedAction::CancelTwap(target.clone())
                .prepare(network, Market::Perps)
                .unwrap(),
            json!({"orderID":0}),
            false,
        ),
        (
            AdvancedAction::CancelTwap(target)
                .prepare(network, Market::Perps)
                .unwrap(),
            json!({"orderID":21}),
            true,
        ),
        (modify.clone(), json!({}), false),
        (modify.clone(), Value::Null, true),
        (modify.clone(), json!({"code":0}), true),
        (modify.clone(), json!({"code":0,"orderID":22}), false),
        (modify.clone(), json!({"code":-1,"orderID":22}), false),
        (modify, json!({"code":0,"orderID":21}), true),
        (
            modify_client.clone(),
            json!({"code":0,"clOrdID":"22"}),
            false,
        ),
        (
            modify_client.clone(),
            json!({"code":0,"clOrdID":"21","orderID":42}),
            true,
        ),
        (modify_client, json!({"code":0,"orderID":42}), true),
        (transfer.clone(), json!({}), false),
        (transfer.clone(), json!({"id":"bad"}), false),
        (transfer.clone(), json!({"id":0}), true),
        (transfer, json!({"id":"321","orderID":999}), true),
    ];
    for (action, data, accepted) in cases {
        let expected_method = match action.action() {
            "newDcaOrder" => Some(Method::POST),
            "cancelDcaOrder" => Some(Method::DELETE),
            _ => None,
        };
        let dca_path = format!(
            "{}/trade/dcas",
            client
                .config()
                .trading(Market::Spot)
                .path()
                .trim_end_matches('/')
        );
        let serve = async {
            let (socket, _) = listener.accept().await.unwrap();
            let service = service_fn(|request: Request<Incoming>| async {
                if let Some(method) = &expected_method {
                    assert_eq!(request.method(), method);
                    assert_eq!(request.uri().path(), dca_path);
                }
                let body = request.into_body().collect().await.unwrap().to_bytes();
                assert_eq!(body.as_ref(), action.body().as_bytes());
                Ok::<_, Infallible>(Response::new(Full::new(Bytes::from(
                    json!({"code":0,"data":data}).to_string(),
                ))))
            });
            hyper::server::conn::http1::Builder::new()
                .keep_alive(false)
                .serve_connection(TokioIo::new(socket), service)
                .await
                .unwrap();
        };
        let (result, ()) = tokio::join!(client.submit(&action, &signer, None), serve);
        if accepted {
            let result = result.unwrap();
            assert_eq!(result.status, "submitted");
            let expected_reference = if action.action() == "newDcaOrder" {
                "21"
            } else {
                action.reference()
            };
            assert_eq!(result.reference, expected_reference);
        } else {
            let error = result.unwrap_err();
            assert_eq!(error.kind, ErrorKind::SubmissionUnknown);
            assert_eq!(error.reference.as_deref(), Some(action.reference()));
        }
    }
}

fn serve_gateway(listener: TcpListener, gateway: Arc<Gateway>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            let (socket, _) = listener.accept().await.unwrap();
            let gateway = gateway.clone();
            tokio::spawn(async move {
                let service = service_fn(move |request| {
                    let gateway = gateway.clone();
                    async move { Ok::<_, Infallible>(gateway.response(request).await) }
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(socket), service)
                    .await;
            });
        }
    })
}

#[tokio::test]
async fn preview_submit_cancel_and_timeout_reconciliation() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = NetworkConfig::new(Network::Testnet)
        .with_gateway(&format!("http://{}", listener.local_addr().unwrap()))
        .unwrap();
    let gateway = Arc::new(Gateway::default());
    let server = serve_gateway(listener, gateway.clone());

    let http = reqwest::Client::builder()
        .timeout(Duration::from_millis(200))
        .build()
        .unwrap();
    let client = TradingClient::with_http_client(config, http);
    let signer = ExternalSigner {
        key: PrivateKeySigner::from_slice(&[0x31; 32]).unwrap(),
        signings: AtomicUsize::new(0),
    };
    let symbol: Symbol = serde_json::from_str(include_str!("fixtures/symbol.json")).unwrap();
    let mut order = OrderRequest {
        account_id: 12345,
        client_order_id: "life-cycle-1".into(),
        side: Side::Buy,
        order: OrderKind::Limit {
            price: "10000".parse().unwrap(),
            quantity: "0.001".parse().unwrap(),
            time_in_force: TimeInForce::PostOnly,
        },
        reduce_only: false,
    };
    let market = Market::Perps;
    let prepared = order.prepare(Network::Testnet, market, &symbol).unwrap();
    let preview = prepared.preview();
    assert_eq!(
        preview["estimated_notional"]
            .as_str()
            .unwrap()
            .parse::<sodex_sdk::Decimal>()
            .unwrap(),
        10.into()
    );
    assert_eq!(preview["status"], "preview");
    assert_eq!(signer.signings.load(Ordering::SeqCst), 0);
    assert!(gateway.requests.lock().unwrap().is_empty());

    let external_nonce = 1_800_000_000_001;
    let submitted = client
        .submit_with_nonce(&prepared, &signer, Some("demo-key"), external_nonce)
        .await
        .unwrap();
    assert_eq!(submitted.status, "submitted");
    assert_eq!(submitted.reference, "life-cycle-1");
    let headers = gateway.order_signatures.lock().unwrap().clone();
    assert_eq!(headers.len(), 1);
    let (nonce, wire_signature) = &headers[0];
    assert_eq!(*nonce, external_nonce);
    let signature: Signature = wire_signature
        .strip_prefix("0x01")
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(
        signature
            .recover_address_from_prehash(&prepared.digest(*nonce))
            .unwrap(),
        signer.address()
    );
    let captured = gateway.requests.lock().unwrap()[0].2.clone();
    assert_eq!(captured, prepared.body());
    let body: Value = serde_json::from_str(&captured).unwrap();
    assert_eq!(preview["account_id"], body["accountID"]);
    assert_eq!(preview["client_order_id"], body["orders"][0]["clOrdID"]);
    let id = OrderReference::Id(101);
    let found = client
        .find_order(
            market,
            signer.address(),
            order.account_id,
            &symbol.name,
            &id,
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found["status"], "NEW");
    let history_query = HistoryQuery {
        account_id: Some(order.account_id),
        ..Default::default()
    };
    let open = client
        .perps_open_orders(signer.address(), &history_query)
        .await
        .unwrap();
    assert_eq!(open.orders[0].attached_order_ids, [201, 202]);
    let serialized = serde_json::to_value(&open.orders[0]).unwrap();
    assert_eq!(serialized["attachedOrderIDs"], json!([201, 202]));
    assert!(serialized.get("attachedOrderIds").is_none());

    let cancel = CancelRequest {
        account_id: order.account_id,
        cancel_id: None,
        target: id.clone(),
    }
    .prepare(Network::Testnet, market, &symbol)
    .unwrap();
    client
        .submit(&cancel, &signer, Some("demo-key"))
        .await
        .unwrap();
    let found = client
        .find_order(
            market,
            signer.address(),
            order.account_id,
            &symbol.name,
            &id,
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found["status"], "CANCELED");
    let history = client
        .perps_order_history(signer.address(), &history_query)
        .await
        .unwrap();
    assert_eq!(history[0].attached_order_ids, [201, 202]);

    let limited = client.perps_symbols().await.unwrap_err();
    assert_eq!(limited.kind, ErrorKind::BusinessRejected);
    assert!(limited.message.contains("HTTP 429"));
    assert!(limited.message.ends_with(": Rate limit exceeded"));
    assert_eq!(limited.retry_after_seconds, Some(4));
    let unavailable = client.perps_tickers(None).await.unwrap_err();
    assert_eq!(unavailable.kind, ErrorKind::ConnectionFailed);
    assert!(unavailable.message.contains("service unavailable"));

    let by_client = CancelRequest {
        account_id: order.account_id,
        cancel_id: None,
        target: OrderReference::ClientId("reordered-cancel".into()),
    }
    .prepare(Network::Testnet, market, &symbol)
    .unwrap();
    let cancel_batch =
        sodex_sdk::trading::advanced::prepare_batch(&[cancel.clone(), by_client]).unwrap();
    let reordered = client
        .submit(&cancel_batch, &signer, Some("demo-key"))
        .await
        .unwrap();
    assert_eq!(reordered.status, "submitted");
    assert_eq!(reordered.items[0].reference, "101");
    assert_eq!(reordered.items[1].reference, "reordered-cancel");
    assert!(reordered.items.iter().all(|item| item.status == "accepted"));
    assert_eq!(reordered.items[0].data.as_ref().unwrap()["orderID"], 101);
    assert_eq!(reordered.data[0]["clOrdID"], "reordered-cancel");

    for (target, expected) in [
        ("in-sequence", Some(["accepted", "rejected"])),
        ("short-cancel", Some(["unknown", "unknown"])),
        ("mixed-conflict", Some(["accepted", "unknown"])),
        ("short-verified", Some(["unknown", "accepted"])),
        ("id-only-batch", Some(["accepted", "accepted"])),
        ("conflicting-batch", Some(["accepted", "unknown"])),
        ("whole-failure", None),
    ] {
        let other = CancelRequest {
            account_id: order.account_id,
            cancel_id: None,
            target: OrderReference::ClientId(target.into()),
        }
        .prepare(Network::Testnet, market, &symbol)
        .unwrap();
        let batch = sodex_sdk::trading::advanced::prepare_batch(&[cancel.clone(), other]).unwrap();
        let result = client.submit(&batch, &signer, Some("demo-key")).await;
        if let Some(expected) = expected {
            let items = result.unwrap().items;
            assert_eq!([items[0].status, items[1].status], expected);
            assert_eq!(
                [items[0].reference.as_str(), items[1].reference.as_str()],
                ["101", target]
            );
        } else {
            assert_eq!(result.unwrap_err().kind, ErrorKind::BusinessRejected);
        }
    }

    order.client_order_id = "submit-limited".into();
    let full = order.prepare(Network::Testnet, market, &symbol).unwrap();
    let error = client
        .submit(&full, &signer, Some("demo-key"))
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::BusinessRejected);
    assert_eq!(error.reference.as_deref(), Some("submit-limited"));
    assert!(error.message.contains("HTTP 429"));
    assert!(
        error
            .message
            .ends_with(": Too many requests. Please try again later.")
    );
    assert_eq!(
        gateway
            .requests
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, _, body)| body.contains("submit-limited"))
            .count(),
        1
    );

    order.client_order_id = "will-reject".into();
    let reject = order.prepare(Network::Testnet, market, &symbol).unwrap();
    let error = client
        .submit(&reject, &signer, Some("demo-key"))
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::BusinessRejected);

    order.client_order_id = "will-timeout".into();
    let delayed = order.prepare(Network::Testnet, market, &symbol).unwrap();
    let error = client
        .submit(&delayed, &signer, Some("demo-key"))
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::SubmissionUnknown);
    assert_eq!(error.reference.as_deref(), Some("will-timeout"));
    let target = OrderReference::ClientId(error.reference.unwrap());
    assert!(
        client
            .find_order(
                market,
                signer.address(),
                order.account_id,
                &symbol.name,
                &target
            )
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        gateway
            .requests
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, _, body)| body.contains("will-timeout"))
            .count(),
        1
    );
    order.client_order_id = "submit-timeout".into();
    let uncertain = order.prepare(Network::Testnet, market, &symbol).unwrap();
    let error = client
        .submit(&uncertain, &signer, Some("demo-key"))
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::SubmissionUnknown);
    assert_eq!(error.reference.as_deref(), Some("submit-timeout"));
    let entries: Vec<_> = ["partial-ok", "partial-reject", "partial-unknown"]
        .into_iter()
        .map(|id| {
            order.client_order_id = id.into();
            order.prepare(Network::Testnet, market, &symbol).unwrap()
        })
        .collect();
    let batch = sodex_sdk::trading::advanced::prepare_batch(&entries).unwrap();
    assert_eq!(batch.preview()["items"][0]["client_order_id"], "partial-ok");
    let result = client
        .submit(&batch, &signer, Some("demo-key"))
        .await
        .unwrap();
    assert_eq!(result.status, "partial");
    assert_eq!(
        result
            .items
            .iter()
            .map(|item| item.status)
            .collect::<Vec<_>>(),
        ["accepted", "rejected", "unknown"]
    );
    assert_eq!(result.items[0].data.as_ref().unwrap()["orderID"], 110);
    assert_eq!(result.items[2].reference, "partial-unknown");
    assert_eq!(
        gateway
            .requests
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, _, body)| body.contains("partial-ok"))
            .count(),
        1
    );
    server.abort();
}

#[tokio::test]
async fn builder_order_sends_canonical_body_and_signs_the_attribution() {
    use sodex_sdk::trading::signing::OrderBuilder;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = NetworkConfig::new(Network::Testnet)
        .with_gateway(&format!("http://{}", listener.local_addr().unwrap()))
        .unwrap();
    let client = TradingClient::new(config).unwrap();
    let symbol: Symbol = serde_json::from_str(include_str!("fixtures/symbol.json")).unwrap();
    let signer = PrivateKeySigner::from_slice(&[0x22; 32]).unwrap();
    let nonce = 123;
    for (market, route, body) in [
        (
            Market::Spot,
            "/api/v1/spot/trade/orders/batch",
            r#"{"accountID":42,"orders":[{"symbolID":1,"clOrdID":"builder-demo","side":1,"type":2,"timeInForce":3,"quantity":"0.001"}],"builder":{"id":456,"fee":10}}"#,
        ),
        (
            Market::Perps,
            "/api/v1/perps/trade/orders",
            r#"{"accountID":42,"symbolID":1,"orders":[{"clOrdID":"builder-demo","modifier":1,"side":1,"type":2,"timeInForce":3,"quantity":"0.001","reduceOnly":false,"positionSide":1}],"builder":{"id":456,"fee":10}}"#,
        ),
    ] {
        let order = OrderRequest {
            account_id: 42,
            client_order_id: "builder-demo".into(),
            side: Side::Buy,
            order: OrderKind::MarketQuantity {
                quantity: "0.001".parse().unwrap(),
            },
            reduce_only: false,
        };
        let action = order
            .prepare_with_builder(
                Network::Testnet,
                market,
                &symbol,
                OrderBuilder { id: 456, fee: 10 },
            )
            .unwrap();
        let serve = async {
            let (socket, _) = listener.accept().await.unwrap();
            let handler = service_fn(|request: Request<Incoming>| async {
                assert_eq!(request.method(), Method::POST);
                assert_eq!(request.uri().path(), route);
                assert_eq!(request.headers()["x-api-key"], "test-builder-key");
                assert_eq!(request.headers()["x-api-nonce"], "123");
                let encoded = request.headers()["x-api-sign"].to_str().unwrap();
                let signature: Signature = encoded.strip_prefix("0x01").unwrap().parse().unwrap();
                assert_eq!(
                    signature
                        .recover_address_from_prehash(&action.digest(nonce))
                        .unwrap(),
                    signer.address()
                );
                assert_eq!(
                    request.into_body().collect().await.unwrap().to_bytes(),
                    body
                );
                Ok::<_, Infallible>(Response::new(Full::new(Bytes::from_static(
                    br#"{"code":0,"data":[{"code":0,"clOrdID":"builder-demo","orderID":101}]}"#,
                ))))
            });
            hyper::server::conn::http1::Builder::new()
                .keep_alive(false)
                .serve_connection(TokioIo::new(socket), handler)
                .await
                .unwrap();
        };
        let (outcome, ()) = tokio::join!(
            client.submit_with_nonce(&action, &signer, Some("test-builder-key"), nonce),
            serve
        );
        assert_eq!(outcome.unwrap().status, "submitted");
    }
}

#[tokio::test]
async fn bound_trader_reuses_rules_and_submits_the_original_signed_action_once() {
    use sodex_sdk::trading::trader::{Order, OrderRef, OrderStatus};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = NetworkConfig::new(Network::Testnet)
        .with_gateway(&format!("http://{}", listener.local_addr().unwrap()))
        .unwrap();
    let gateway = Arc::new(Gateway {
        serve_symbols: true,
        ..Default::default()
    });
    let server = serve_gateway(listener, gateway.clone());
    let client = TradingClient::new(config).unwrap();
    let key = PrivateKeySigner::from_slice(&[0x22; 32]).unwrap();
    let trader = client.trader_with_api_key(12345, &key, "demo-key");
    let perps = trader.perps();
    let (first, second) = tokio::join!(perps.instrument("btc-usd"), perps.instrument("BTC-USD"));
    let instrument = first.unwrap();
    second.unwrap();
    let base = Order::post_only(Side::Buy, 10000.into(), "0.001".parse().unwrap());
    let order = base.clone().client_id("life-cycle-1");
    let low = OrderRequest {
        account_id: 12345,
        client_order_id: "life-cycle-1".into(),
        side: Side::Buy,
        order: order.kind,
        reduce_only: false,
    }
    .prepare(Network::Testnet, Market::Perps, instrument.symbol())
    .unwrap();
    let prepared = perps.prepare_order(&instrument, &order).await.unwrap();
    assert_eq!(prepared.body(), low.body());
    let receipt = perps.place_order("BTC-USD", order).await.unwrap();
    assert!(
        matches!(receipt.items[0].order_ref(), Some(OrderRef::ClientId(id)) if id == "life-cycle-1")
    );
    assert_eq!(receipt.items[0].order_id, Some(101));
    assert_eq!(receipt.status, OrderStatus::Submitted);
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
    assert_eq!(
        gateway.requests.lock().unwrap()[1],
        (
            Method::POST,
            "/api/v1/perps/trade/orders".into(),
            low.body().into()
        )
    );
    let (nonce, signature) = gateway.order_signatures.lock().unwrap()[0].clone();
    let signature: Signature = signature.strip_prefix("0x01").unwrap().parse().unwrap();
    assert_eq!(
        signature
            .recover_address_from_prehash(&low.digest(nonce))
            .unwrap(),
        key.address()
    );

    let batch = perps
        .place_orders([
            (&instrument, base.clone().client_id("partial-ok")),
            (&instrument, base.clone().client_id("partial-reject")),
        ])
        .await
        .unwrap();
    assert_eq!(batch.status, OrderStatus::Partial);
    assert_eq!(batch.items[0].order_id, Some(110));
    assert_eq!(batch.items[1].status, OrderStatus::Rejected);
    assert_eq!(batch.items[1].reference, "partial-reject");
    let before = gateway.requests.lock().unwrap().len();
    assert!(
        trader
            .spot()
            .place_order(&instrument, base.clone())
            .await
            .is_err()
    );
    assert!(
        perps
            .place_orders([
                ("BTC-USD", base.clone()),
                ("ETH-USD", base.clone().client_id("second"))
            ])
            .await
            .is_err()
    );
    assert!(
        perps
            .place_orders([("BTC-USD", base.clone()), ("BTC-USD", base.clone())])
            .await
            .is_err()
    );
    assert_eq!(gateway.requests.lock().unwrap().len(), before);
    let zero = client.trader(0, &key).spot();
    assert_eq!(
        zero.open_orders(key.address(), HistoryQuery::default())
            .await
            .unwrap_err()
            .kind,
        ErrorKind::InvalidInput
    );
    assert_eq!(
        zero.find_order(key.address(), "BTC-USD", &OrderRef::Id(1))
            .await
            .unwrap_err()
            .kind,
        ErrorKind::InvalidInput
    );
    // A lazy batch must stop at the first excess item, without consuming the rest.
    let oversized = (0..).map(|i| {
        assert!(i <= 100);
        (&instrument, base.clone().client_id(format!("batch-{i}")))
    });
    assert_eq!(
        perps.place_orders(oversized).await.unwrap_err().kind,
        ErrorKind::InvalidInput
    );
    let changes = sodex_sdk::trading::trader::StopChanges {
        stop_price: Some("0.11".parse().unwrap()),
        ..Default::default()
    };
    assert_eq!(
        perps
            .modify_stop_order(&instrument, OrderRef::Id(1), changes)
            .await
            .unwrap_err()
            .kind,
        ErrorKind::InvalidInput
    );
    assert_eq!(gateway.requests.lock().unwrap().len(), before);
    let unknown = perps
        .place_order(&instrument, base.client_id("submit-timeout"))
        .await
        .unwrap_err();
    assert_eq!(unknown.kind, ErrorKind::SubmissionUnknown);
    assert_eq!(unknown.reference.as_deref(), Some("submit-timeout"));
    assert_eq!(gateway.requests.lock().unwrap().len(), before + 1);
    assert_ne!(
        Order::market_funds(Side::Buy, 10.into()).client_order_id,
        Order::market_funds(Side::Buy, 10.into()).client_order_id
    );
    let spot = trader.spot();
    let canceled = spot
        .cancel_order_with_id("BTC-USD", OrderRef::Id(101), Some("audit-cancel".into()))
        .await;
    // The mock echoes another request ID. The cancellation must remain unknown.
    assert_eq!(canceled.unwrap_err().kind, ErrorKind::SubmissionUnknown);
    {
        let requests = gateway.requests.lock().unwrap();
        let (_, route, body) = requests.last().unwrap();
        assert!(route.ends_with("/spot/trade/orders/batch"));
        let item = &serde_json::from_str::<Value>(body).unwrap()["cancels"][0];
        assert_eq!(item["clOrdID"], "audit-cancel");
        assert_eq!(item["orderID"], 101);
    }
    let mismatched = spot
        .cancel_orders_with_ids([("BTC-USD", OrderRef::Id(102), Some("life-cycle-1".into()))])
        .await
        .unwrap();
    assert_eq!(mismatched.items[0].status, OrderStatus::Unknown);
    assert!(mismatched.items[0].order_ref().is_none());
    assert!(mismatched.items[0].order_id.is_none());
    use sodex_sdk::trading::trader::{Replace, StopChanges};
    let modified = perps
        .modify_stop_order(
            &instrument,
            OrderRef::client_id("life-cycle-1"),
            StopChanges {
                stop_price: Some(10000.into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(modified.items[0].order_id, Some(999));
    let perps_cancel = perps
        .cancel_order(&instrument, OrderRef::client_id("life-cycle-1"))
        .await
        .unwrap();
    let spot_cancel = spot
        .cancel_order_with_id(
            "BTC-USD",
            OrderRef::client_id("original"),
            Some("life-cycle-1".into()),
        )
        .await
        .unwrap();
    let replaced = perps
        .replace_order(
            &instrument,
            OrderRef::Id(42),
            Replace::price(10000.into()).client_id("life-cycle-1"),
        )
        .await
        .unwrap();
    for (receipt, expected) in [
        (modified, "life-cycle-1"),
        (perps_cancel, "life-cycle-1"),
        (spot_cancel, "original"),
        (replaced, "life-cycle-1"),
    ] {
        assert!(
            matches!(receipt.items[0].order_ref(), Some(OrderRef::ClientId(id)) if id == expected)
        );
    }
    for target in ["id-only-single", "no-echo-single"] {
        let receipt = perps
            .cancel_order(&instrument, OrderRef::client_id(target))
            .await
            .unwrap();
        assert!(
            matches!(receipt.items[0].order_ref(), Some(OrderRef::ClientId(id)) if id == target)
        );
    }
    assert_eq!(
        perps
            .cancel_order(&instrument, OrderRef::client_id("conflicting-single"))
            .await
            .unwrap_err()
            .kind,
        ErrorKind::SubmissionUnknown
    );
    let conflict = perps
        .cancel_order(&instrument, OrderRef::client_id("failed-single"))
        .await
        .unwrap_err();
    assert_eq!(conflict.kind, ErrorKind::SubmissionUnknown);
    let batch = perps
        .cancel_orders([
            (&instrument, OrderRef::Id(101)),
            (&instrument, OrderRef::client_id("failed-batch")),
        ])
        .await
        .unwrap();
    assert!(
        batch
            .items
            .iter()
            .all(|item| item.status == OrderStatus::Unknown)
    );
    let replacement = Replace::price(10000.into())
        .client_id("submit-timeout")
        .prepare(12345, &instrument, OrderRef::Id(42))
        .unwrap();
    let error = client
        .submit(&replacement, &key, Some("demo-key"))
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::SubmissionUnknown);
    assert_eq!(error.reference.as_deref(), Some("submit-timeout"));
    use sodex_sdk::trading::advanced::{AdvancedAction, ReplaceOrders};
    let mut replacements: ReplaceOrders = serde_json::from_str(replacement.body()).unwrap();
    let mut second = replacements.orders[0].clone();
    second.cl_ord_id = "second-replacement".into();
    second.orig_order_id = Some(43);
    replacements.orders.push(second);
    let batch = AdvancedAction::Replace(replacements)
        .prepare(Network::Testnet, Market::Perps)
        .unwrap();
    assert_eq!(batch.reference(), "submit-timeout,second-replacement");
    assert_eq!(batch.preview()["reference"], batch.reference());
    let lookup = client
        .trader(555, &key)
        .perps()
        .find_order(key.address(), "btc-usd", &OrderRef::Id(101))
        .await
        .unwrap();
    assert!(
        matches!(lookup, sodex_sdk::trading::trader::OrderLookup::Found(row) if row.common().status == "FILLED")
    );
    server.abort();
}

#[tokio::test]
async fn high_level_previews_match_exchange_signing_vectors() {
    use sodex_sdk::trading::{
        advanced::{DcaSchedule, ScheduleKind},
        trader::{DcaParams, Order, OrderBuilder, OrderRef, Replace, TwapParams},
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = TradingClient::new(
        NetworkConfig::new(Network::Testnet)
            .with_gateway(&format!("http://{}", listener.local_addr().unwrap()))
            .unwrap(),
    )
    .unwrap();
    let server = serve_gateway(
        listener,
        Arc::new(Gateway {
            serve_symbols: true,
            ..Default::default()
        }),
    );
    let instrument = client.instrument(Market::Perps, "BTC-USD").await.unwrap();
    let vectors: Value =
        serde_json::from_str(include_str!("fixtures/exchange-signing-vectors.json")).unwrap();
    use sodex_sdk::trading::trader::{StopOrder, StopType};
    let builder = OrderBuilder { id: 456, fee: 10 };
    let stop = StopOrder::market(StopType::StopLoss, 900.into()).quantity(1.into());
    let entry = Order::limit(Side::Buy, 1000.into(), 1.into()).with_builder(builder);
    let bracket = entry
        .prepare_bracket(5, &instrument, vec![stop.clone()])
        .unwrap();
    let conditional = stop
        .prepare_stop(5, &instrument, Side::Sell, true, Some(builder))
        .unwrap();
    for action in [bracket, conditional] {
        assert_eq!(action.preview()["builder"], json!({"id":456,"fee":10}));
        assert_eq!(
            serde_json::from_str::<Value>(action.body()).unwrap()["builder"],
            action.preview()["builder"]
        );
    }
    let invalid = DcaParams {
        side: Side::Buy,
        amount: 100.into(),
        min_price: Some("8.11".parse().unwrap()),
        max_price: None,
        schedule: DcaSchedule {
            kind: ScheduleKind::Daily,
            hour: 5,
            day: None,
        },
        randomize: false,
        immediate: false,
    };
    assert_eq!(
        invalid.prepare(5, &instrument).unwrap_err().kind,
        ErrorKind::InvalidInput
    );
    let invalid = TwapParams {
        side: Side::Buy,
        quantity: "0.000001".parse().unwrap(),
        minutes: 5,
        randomize: false,
        reduce_only: false,
    };
    assert_eq!(
        invalid.prepare(5, &instrument).unwrap_err().kind,
        ErrorKind::InvalidInput
    );
    let actions = [
        Order::market_quantity(Side::Buy, "0.001".parse().unwrap())
            .client_id("builder-one")
            .with_builder(OrderBuilder { id: 456, fee: 10 })
            .prepare(42, &instrument)
            .unwrap(),
        Replace::price("8.1".parse().unwrap())
            .with_quantity(2.into())
            .client_id("amend")
            .prepare(5, &instrument, OrderRef::Id(3))
            .unwrap(),
        TwapParams {
            side: Side::Buy,
            quantity: "0.125".parse().unwrap(),
            minutes: 5,
            randomize: false,
            reduce_only: false,
        }
        .prepare(5, &instrument)
        .unwrap(),
        DcaParams {
            side: Side::Buy,
            amount: 10.into(),
            schedule: DcaSchedule {
                kind: ScheduleKind::Daily,
                hour: 5,
                day: None,
            },
            min_price: Some("8.1".parse().unwrap()),
            max_price: Some(12.into()),
            randomize: false,
            immediate: true,
        }
        .prepare(5, &instrument)
        .unwrap(),
    ];
    for action in actions {
        let case = vectors["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["action"] == action.action())
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(action.body()).unwrap(),
            case["params"]
        );
        assert_eq!(
            format!("{:#x}", action.payload_hash()),
            case["payload_hash"]
        );
        assert_eq!(
            format!("{:#x}", action.digest(vectors["nonce"].as_u64().unwrap())),
            case["digest"]
        );
    }
    server.abort();
}
