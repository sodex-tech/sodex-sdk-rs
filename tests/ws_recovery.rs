#![cfg(feature = "ws")]

use futures::{SinkExt, StreamExt};
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use sodex_sdk::{
    Market, Network, NetworkConfig,
    trading::ws::{Channel, Event, EventStream, Subscription},
};
use std::time::Duration;
use tokio::{net::TcpListener, sync::mpsc};
use yawc::{Frame, HttpWebSocket, WebSocket};

#[tokio::test]
async fn subscription_rejections_report_gateway_detail_and_end_the_stream() {
    for (payload, detail) in [
        (
            r#"{"op":"error","code":"429","error":"rate limit exceeded, retry after 5s"}"#,
            "429: rate limit exceeded, retry after 5s",
        ),
        (
            r#"{"op":"subscribe","success":false,"error":"symbol not found"}"#,
            "symbol not found",
        ),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let config = NetworkConfig::new(Network::Testnet)
            .with_websocket(&format!("ws://{}", listener.local_addr().unwrap()))
            .unwrap();
        let mock = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let service = service_fn(move |request| async move {
                let (response, upgraded) = WebSocket::upgrade(request)?;
                tokio::spawn(async move {
                    let mut ws = upgraded.await.unwrap();
                    ws.next().await.unwrap();
                    ws.send(Frame::text(payload)).await.unwrap();
                });
                Ok::<_, yawc::WebSocketError>(response)
            });
            hyper::server::conn::http1::Builder::new()
                .serve_connection(TokioIo::new(socket), service)
                .with_upgrades()
                .await
                .unwrap();
        });
        let mut stream = EventStream::subscribe(
            &config,
            Market::Perps,
            Subscription::l2_book("BTC-USD").unwrap(),
        )
        .unwrap();
        let event = tokio::time::timeout(Duration::from_secs(3), stream.next())
            .await
            .unwrap();
        let Some(Event::Error { error }) = event else {
            panic!("expected a terminal gateway error")
        };
        assert_eq!(error.kind, sodex_sdk::ErrorKind::BusinessRejected);
        assert!(error.message.contains(detail));
        assert!(stream.next().await.is_none());
        mock.await.unwrap();
    }
}

async fn mock_stream(request: Subscription) -> (TcpListener, EventStream) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = NetworkConfig::new(Network::Testnet)
        .with_websocket(&format!("ws://{}", listener.local_addr().unwrap()))
        .unwrap();
    let stream = EventStream::subscribe(&config, Market::Perps, request).unwrap();
    (listener, stream)
}

async fn accept_subscription(listener: &TcpListener, params: &Value) -> HttpWebSocket {
    tokio::time::timeout(Duration::from_secs(5), async {
        let (io, _) = listener.accept().await.unwrap();
        let (tx, mut rx) = mpsc::channel(1);
        tokio::spawn(async move {
            let handler = service_fn(move |request| {
                let (response, upgrade) = WebSocket::upgrade(request).unwrap();
                assert!(tx.try_send(upgrade).is_ok());
                async { Ok::<_, yawc::WebSocketError>(response) }
            });
            hyper::server::conn::http1::Builder::new()
                .serve_connection(TokioIo::new(io), handler)
                .with_upgrades()
                .await
                .unwrap();
        });
        let mut ws = rx.recv().await.unwrap().await.unwrap();
        let frame = ws.next().await.unwrap();
        let request: Value = serde_json::from_slice(frame.payload()).unwrap();
        assert_eq!(request, json!({"op":"subscribe","params":params}));
        ws.send(Frame::text(r#"{"op":"subscribe","success":true}"#))
            .await
            .unwrap();
        ws
    })
    .await
    .unwrap()
}

async fn next_event(stream: &mut EventStream) -> Event {
    tokio::time::timeout(Duration::from_secs(3), stream.next())
        .await
        .unwrap()
        .unwrap()
}

async fn book_frame(
    ws: &mut HttpWebSocket,
    channel: &str,
    kind: &str,
    last: u64,
    first: Option<u64>,
) {
    let mut data = json!({"s":"BTC-USD","E":1,"u":last,"a":[],"b":[]});
    if let Some(first) = first {
        data["U"] = json!(first);
    }
    ws.send(Frame::text(
        json!({"channel":channel,"type":kind,"data":data}).to_string(),
    ))
    .await
    .unwrap();
}

#[tokio::test]
async fn l4_requires_exact_sequence_and_a_fresh_snapshot_after_reconnect() {
    let params = json!({"channel":"l4Book","symbol":"BTC-USD"});
    let request = Subscription::new(
        Channel::L4Book,
        serde_json::from_value(json!({"symbol":"BTC-USD"})).unwrap(),
    )
    .unwrap();
    let (listener, mut stream) = mock_stream(request).await;
    let mut ws = accept_subscription(&listener, &params).await;
    assert!(matches!(next_event(&mut stream).await, Event::Connected));
    book_frame(&mut ws, "l4Book", "snapshot", 10, None).await;
    assert!(
        matches!(next_event(&mut stream).await, Event::Data { kind, .. } if kind == "snapshot")
    );
    book_frame(&mut ws, "l4Book", "update", 11, Some(9)).await;
    assert!(matches!(
        next_event(&mut stream).await,
        Event::Gap {
            expected: Some(11),
            received: Some(9)
        }
    ));
    assert!(matches!(
        next_event(&mut stream).await,
        Event::Disconnected { .. }
    ));

    let mut ws = accept_subscription(&listener, &params).await;
    assert!(matches!(next_event(&mut stream).await, Event::Recovered));
    book_frame(&mut ws, "l4Book", "update", 11, Some(11)).await;
    assert!(matches!(
        next_event(&mut stream).await,
        Event::Gap {
            expected: None,
            received: Some(11)
        }
    ));
    assert!(matches!(
        next_event(&mut stream).await,
        Event::Disconnected { .. }
    ));

    let mut ws = accept_subscription(&listener, &params).await;
    assert!(matches!(next_event(&mut stream).await, Event::Recovered));
    book_frame(&mut ws, "l4Book", "snapshot", 20, None).await;
    assert!(
        matches!(next_event(&mut stream).await, Event::Data { kind, .. } if kind == "snapshot")
    );
    book_frame(&mut ws, "l4Book", "update", 20, Some(19)).await;
    book_frame(&mut ws, "l4Book", "future", 99, None).await;
    assert!(matches!(next_event(&mut stream).await, Event::Data { kind, .. } if kind == "future"));
    book_frame(&mut ws, "l4Book", "update", 23, Some(21)).await;
    assert!(matches!(next_event(&mut stream).await, Event::Data { data, .. } if data["u"] == 23));
    book_frame(&mut ws, "l4Book", "update", 25, Some(25)).await;
    assert!(matches!(
        next_event(&mut stream).await,
        Event::Gap {
            expected: Some(24),
            received: Some(25)
        }
    ));
    assert!(matches!(
        next_event(&mut stream).await,
        Event::Disconnected { .. }
    ));
    stream.close().await;
}

#[tokio::test]
async fn l2_snapshots_replace_the_view_without_continuity_checks() {
    let (listener, mut stream) = mock_stream(Subscription::l2_book("BTC-USD").unwrap()).await;
    let mut ws =
        accept_subscription(&listener, &json!({"channel":"l2Book","symbol":"BTC-USD"})).await;
    assert!(matches!(next_event(&mut stream).await, Event::Connected));
    for id in [10, 18] {
        book_frame(&mut ws, "l2Book", "snapshot", id, None).await;
        assert!(
            matches!(next_event(&mut stream).await, Event::Data { data, kind, .. } if kind == "snapshot" && data["u"] == id)
        );
    }
    stream.close().await;
    assert!(
        tokio::time::timeout(Duration::from_secs(3), ws.next())
            .await
            .unwrap()
            .is_none()
    );
}

// Advance protocol timers while keeping real time for the loopback handshake and I/O.
async fn elapse(seconds: u64) {
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(seconds)).await;
    tokio::time::resume();
}

#[tokio::test]
async fn only_application_pong_clears_the_heartbeat_deadline() {
    let (listener, mut stream) = mock_stream(Subscription::trades(&["BTC-USD"]).unwrap()).await;
    let params = json!({"channel":"trade","symbols":["BTC-USD"]});
    let mut ws = accept_subscription(&listener, &params).await;
    assert!(matches!(next_event(&mut stream).await, Event::Connected));
    for respond in [true, false] {
        elapse(21).await;
        let frame = tokio::time::timeout(Duration::from_secs(3), ws.next())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(frame.payload()).unwrap(),
            json!({"op":"ping"})
        );
        if respond {
            ws.send(Frame::text(r#"{"op":"pong"}"#)).await.unwrap();
        }
        for _ in 0..4 {
            elapse(4).await;
            ws.send(Frame::text(
                r#"{"channel":"trade","type":"update","data":[]}"#,
            ))
            .await
            .unwrap();
            assert!(matches!(next_event(&mut stream).await, Event::Data { .. }));
        }
        elapse(5).await;
        if respond {
            ws.send(Frame::text(
                r#"{"channel":"trade","type":"update","data":[]}"#,
            ))
            .await
            .unwrap();
            assert!(matches!(next_event(&mut stream).await, Event::Data { .. }));
        }
    }
    assert!(
        matches!(next_event(&mut stream).await, Event::Disconnected { reason } if reason.contains("pong timed out"))
    );
    let _ws = accept_subscription(&listener, &params).await;
    assert!(matches!(next_event(&mut stream).await, Event::Recovered));
    stream.close().await;
}

#[tokio::test]
async fn typed_account_trade_uses_the_subscription_market() {
    use sodex_sdk::trading::{
        ws::{Channel, TypedEvent},
        ws_types::StreamData,
    };

    for market in [Market::Perps, Market::Spot] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let config = NetworkConfig::new(Network::Testnet)
            .with_websocket(&format!("ws://{}", listener.local_addr().unwrap()))
            .unwrap();
        let mock = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let service = service_fn(|request| async move {
                let (response, upgraded) = WebSocket::upgrade(request)?;
                tokio::spawn(async move {
                    let mut ws = upgraded.await.unwrap();
                    ws.next().await.unwrap();
                    for frame in [
                        r#"{"op":"subscribe","success":true}"#,
                        r#"{"channel":"accountTrade","data":{}}"#,
                        r#"{"channel":"accountTrade","data":[{"E":1,"T":1,"t":3,"s":"BTC-USD","i":7,"c":"client","S":"BUY","p":"30","q":"2","f":"0","m":false,"d":"LONG"}]}"#,
                    ] {
                        ws.send(Frame::text(frame)).await.unwrap();
                    }
                });
                Ok::<_, yawc::WebSocketError>(response)
            });
            hyper::server::conn::http1::Builder::new()
                .serve_connection(TokioIo::new(socket), service)
                .with_upgrades()
                .await
                .unwrap();
        });
        let mut stream = EventStream::subscribe(
            &config,
            market,
            Subscription::new(Channel::AccountTrade, Default::default()).unwrap(),
        )
        .unwrap();
        tokio::time::timeout(Duration::from_secs(3), async {
            assert!(matches!(
                stream.next_typed().await.unwrap(),
                Some(TypedEvent::Connected)
            ));
            assert_eq!(
                stream.next_typed().await.unwrap_err().kind,
                sodex_sdk::ErrorKind::DecodeFailed
            );
            let Some(TypedEvent::Data { data, .. }) = stream.next_typed().await.unwrap() else {
                panic!("expected trade")
            };
            assert!(matches!(
                (market, data),
                (Market::Perps, StreamData::PerpsAccountTrades(_))
                    | (Market::Spot, StreamData::SpotAccountTrades(_))
            ));
        })
        .await
        .unwrap();
        stream.close().await;
        mock.await.unwrap();
    }
}

#[tokio::test]
async fn malformed_l4_levels_invalidate_the_book_before_delivery() {
    let params = json!({"channel":"l4Book","symbol":"BTC-USD"});
    let request = Subscription::new(
        Channel::L4Book,
        serde_json::from_value(json!({"symbol":"BTC-USD"})).unwrap(),
    )
    .unwrap();
    let (listener, mut stream) = mock_stream(request).await;
    let mut ws = accept_subscription(&listener, &params).await;
    assert!(matches!(next_event(&mut stream).await, Event::Connected));
    book_frame(&mut ws, "l4Book", "snapshot", 10, None).await;
    assert!(matches!(next_event(&mut stream).await, Event::Data { .. }));
    for kind in ["update", "snapshot"] {
        ws.send(Frame::text(json!({"channel":"l4Book","type":kind,"data":{"s":"BTC-USD","E":1,"U":11,"u":11,"b":[["bad-price","1"]]}}).to_string())).await.unwrap();
        assert!(
            matches!(next_event(&mut stream).await, Event::Disconnected {reason} if reason.contains("invalid L4"))
        );
        ws = accept_subscription(&listener, &params).await;
        assert!(matches!(next_event(&mut stream).await, Event::Recovered));
    }
    book_frame(&mut ws, "l4Book", "update", 12, Some(12)).await;
    assert!(matches!(
        next_event(&mut stream).await,
        Event::Gap { expected: None, .. }
    ));
    assert!(matches!(
        next_event(&mut stream).await,
        Event::Disconnected { .. }
    ));
    let mut ws = accept_subscription(&listener, &params).await;
    assert!(matches!(next_event(&mut stream).await, Event::Recovered));
    book_frame(&mut ws, "l4Book", "snapshot", 25, None).await;
    book_frame(&mut ws, "l4Book", "update", 26, Some(26)).await;
    for id in [25, 26] {
        assert!(matches!(next_event(&mut stream).await, Event::Data {data,..} if data["u"] == id));
    }
    stream.close().await;
}
