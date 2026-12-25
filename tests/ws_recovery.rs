#![cfg(feature = "ws")]

use futures::{FutureExt, SinkExt, StreamExt};
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use sodex_sdk::{
    ErrorKind, Market, Network, NetworkConfig,
    trading::ws::{Channel, Event, EventStream, Subscription},
};
use std::time::Duration;
use tokio::{net::TcpListener, sync::mpsc, time::Instant};
use yawc::{Frame, HttpWebSocket, OpCode, WebSocket};

const USER: &str = "0xabcdef0000000000000000000000000000000000";

#[tokio::test]
async fn subscription_rejections_report_gateway_detail_and_end_the_stream() {
    for (payload, detail) in [
        (
            r#"{"op":"error","code":"-32602","error":"invalid channel"}"#,
            "-32602: invalid channel",
        ),
        (
            r#"{"op":"subscribe","success":false,"error":"symbol not found"}"#,
            "symbol not found",
        ),
    ] {
        let (listener, mut stream) = mock_stream(Subscription::l2_book("BTC-USD").unwrap()).await;
        let params = json!({"channel":"l2Book","symbol":"BTC-USD"});
        let mut ws = receive_subscription(&listener, &params).await;
        ws.send(Frame::text(payload)).await.unwrap();
        let error = terminal_error(&mut stream).await;
        assert!(error.message.contains(detail));
    }
}

async fn mock_stream(request: Subscription) -> (TcpListener, EventStream) {
    mock_market_stream(Market::Perps, request).await
}

async fn mock_market_stream(market: Market, request: Subscription) -> (TcpListener, EventStream) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = NetworkConfig::new(Network::Testnet)
        .with_websocket(&format!("ws://{}", listener.local_addr().unwrap()))
        .unwrap();
    let stream = EventStream::subscribe(&config, market, request).unwrap();
    (listener, stream)
}

async fn receive_subscription(listener: &TcpListener, params: &Value) -> HttpWebSocket {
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
        ws
    })
    .await
    .unwrap()
}

async fn accept_subscription(listener: &TcpListener, params: &Value) -> HttpWebSocket {
    let mut ws = receive_subscription(listener, params).await;
    let symbol = params.get("symbol").unwrap_or(&params["symbols"][0]);
    subscribe_ack(
        &mut ws,
        json!({"channel":params["channel"],"symbol":symbol}),
    )
    .await;
    ws
}

async fn subscribe_ack(ws: &mut HttpWebSocket, result: Value) {
    let frame = json!({"op":"subscribe","success":true,"result":result});
    ws.send(Frame::text(frame.to_string())).await.unwrap();
}

async fn assert_no_event_after_frames(ws: &mut HttpWebSocket, stream: &mut EventStream) {
    // yawc answers a protocol ping after the SDK has processed the preceding frames.
    let marker = b"ack barrier";
    ws.send(Frame::ping(marker.as_slice())).await.unwrap();
    let pong = tokio::time::timeout(Duration::from_secs(3), ws.next())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(pong.opcode(), OpCode::Pong);
    assert_eq!(pong.payload().as_ref(), marker);
    assert!(stream.next().now_or_never().is_none());
}

#[tokio::test]
async fn account_subscription_requires_each_matching_ack_on_every_connection() {
    let symbols = ["BTC-USD", "ETH-USD"];
    let request = Subscription::account_trades(USER.parse().unwrap(), Some(7), Some(&symbols));
    let params = json!({"channel":"accountTrade","user":USER,"accountID":7,"symbols":symbols});
    let (listener, mut stream) = mock_stream(request.unwrap()).await;
    let ack = |symbol| json!({"channel":"accountTrade","user":USER,"accountID":7,"symbol":symbol});
    let mut ws = receive_subscription(&listener, &params).await;
    for symbol in ["SOL-USD", symbols[0], symbols[0]] {
        subscribe_ack(&mut ws, ack(symbol)).await;
    }
    assert_no_event_after_frames(&mut ws, &mut stream).await;
    elapse(21).await;
    assert_disconnected(&mut stream, "acknowledgement timed out").await;

    let mut ws = receive_subscription(&listener, &params).await;
    subscribe_ack(&mut ws, ack(symbols[1])).await;
    assert_no_event_after_frames(&mut ws, &mut stream).await;
    subscribe_ack(&mut ws, ack(symbols[0])).await;
    assert!(matches!(next_event(&mut stream).await, Event::Recovered));
    stream.close().await;
}

async fn reject_handshake(listener: &TcpListener, status: u16) -> Instant {
    let accepted = tokio::time::timeout(Duration::from_secs(6), listener.accept()).await;
    let (io, _) = accepted.unwrap().unwrap();
    let arrival = Instant::now();
    let service = service_fn(move |_| async move {
        hyper::Response::builder()
            .status(status)
            .body(http_body_util::Empty::<hyper::body::Bytes>::new())
    });
    hyper::server::conn::http1::Builder::new()
        .keep_alive(false)
        .serve_connection(TokioIo::new(io), service)
        .await
        .unwrap();
    arrival
}

#[tokio::test]
async fn terminal_handshake_status_ends_the_stream() {
    for status in [400, 403, 404] {
        let (listener, mut stream) = mock_stream(Subscription::trades(&["BTC-USD"]).unwrap()).await;
        reject_handshake(&listener, status).await;
        assert_eq!(terminal_error(&mut stream).await.http_status, Some(status));
    }
}
async fn terminal_error(stream: &mut EventStream) -> sodex_sdk::Error {
    let Event::Error { error } = next_event(stream).await else {
        panic!("expected terminal error")
    };
    assert_eq!(error.kind, ErrorKind::BusinessRejected);
    let end = tokio::time::timeout(Duration::from_secs(3), stream.next()).await;
    assert!(end.unwrap().is_none());
    error
}

#[tokio::test]
async fn transient_handshake_and_subscribe_failures_recover() {
    let params = json!({"channel":"trade","symbols":["BTC-USD"]});
    let (listener, mut stream) = mock_stream(Subscription::trades(&["BTC-USD"]).unwrap()).await;
    // Real time keeps the loopback handshake from advancing the quota timer.
    let start = reject_handshake(&listener, 429).await;
    assert_disconnected(&mut stream, "429").await;
    let retry = reject_handshake(&listener, 503).await;
    assert!(retry - start >= Duration::from_secs(5));
    assert_disconnected(&mut stream, "503").await;
    // After HTTP 429, next_backoff raises the delay to 10s before capping non-429 retries at 15s.
    elapse(11).await;

    let state = r#"{"op":"subscribe","success":false,"error":"State Unavailable"}"#;
    let limit = r#"{"op":"error","code":"429","error":"rate limit exceeded, retry after 5s"}"#;
    for (frame, detail) in [(state, "State Unavailable"), (limit, "429")] {
        let mut ws = receive_subscription(&listener, &params).await;
        ws.send(Frame::text(frame)).await.unwrap();
        assert_disconnected(&mut stream, detail).await;
        elapse(16).await;
    }
    let _ws = accept_subscription(&listener, &params).await;
    assert!(matches!(next_event(&mut stream).await, Event::Recovered));
    stream.close().await;
}

async fn assert_disconnected(stream: &mut EventStream, detail: &str) {
    let Event::Disconnected { reason } = next_event(stream).await else {
        panic!("expected a disconnect")
    };
    assert!(reason.contains(detail), "{reason}");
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
    use sodex_sdk::trading::{ws::TypedEvent, ws_types::StreamData};

    let user = USER.parse().unwrap();
    let frames = [
        r#"{"channel":"accountTrade","data":{}}"#,
        r#"{"channel":"accountTrade","data":[{"E":1,"T":1,"t":3,"s":"BTC-USD","i":7,"c":"client","S":"BUY","p":"30","q":"2","f":"0","m":false,"d":"LONG"}]}"#,
    ];
    for market in [Market::Perps, Market::Spot] {
        let request = Subscription::account_trades(user, None, None).unwrap();
        let (listener, mut stream) = mock_market_stream(market, request).await;
        let params = json!({"channel":"accountTrade","user":USER});
        let mut ws = receive_subscription(&listener, &params).await;
        subscribe_ack(&mut ws, params).await;
        for frame in frames {
            ws.send(Frame::text(frame)).await.unwrap();
        }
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

#[tokio::test]
async fn a_wrong_symbol_snapshot_is_rejected_before_delivery() {
    for (channel, name) in [(Channel::L2Book, "l2Book"), (Channel::L4Book, "l4Book")] {
        let params = json!({"channel":name,"symbol":"btc-usd"});
        let request = Subscription::new(
            channel,
            serde_json::from_value(json!({"symbol":"btc-usd"})).unwrap(),
        )
        .unwrap();
        let (listener, mut stream) = mock_stream(request).await;
        let mut ws = accept_subscription(&listener, &params).await;
        assert!(matches!(next_event(&mut stream).await, Event::Connected));
        for (incoming, symbol) in [(name, "ETH-USD"), ("trade", "BTC-USD")] {
            ws.send(Frame::text(json!({"channel":incoming,"type":"snapshot","data":{"s":symbol,"E":1,"u":10,"a":[],"b":[]}}).to_string())).await.unwrap();
            assert!(
                matches!(next_event(&mut stream).await, Event::Disconnected {reason} if reason.contains("does not match"))
            );
            ws = accept_subscription(&listener, &params).await;
            assert!(matches!(next_event(&mut stream).await, Event::Recovered));
        }
        book_frame(&mut ws, name, "snapshot", 20, None).await;
        assert!(matches!(next_event(&mut stream).await, Event::Data {data,..} if data["u"] == 20));
        stream.close().await;
    }
}

#[tokio::test]
async fn contiguous_wrong_symbol_update_invalidates_the_l4_book() {
    let request = Subscription::new(
        Channel::L4Book,
        serde_json::from_value(json!({"symbol":"BTC-USD"})).unwrap(),
    )
    .unwrap();
    let params = json!({"channel":"l4Book","symbol":"BTC-USD"});
    let (listener, mut stream) = mock_stream(request).await;
    let mut ws = accept_subscription(&listener, &params).await;
    assert!(matches!(next_event(&mut stream).await, Event::Connected));
    book_frame(&mut ws, "l4Book", "snapshot", 10, None).await;
    assert!(matches!(next_event(&mut stream).await, Event::Data { .. }));
    ws.send(Frame::text(json!({"channel":"l4Book","type":"update","data":{"s":"ETH-USD","E":1,"U":11,"u":11,"a":[],"b":[]}}).to_string())).await.unwrap();
    assert!(
        matches!(next_event(&mut stream).await, Event::Disconnected {reason} if reason.contains("does not match"))
    );
    let mut ws = accept_subscription(&listener, &params).await;
    assert!(matches!(next_event(&mut stream).await, Event::Recovered));
    book_frame(&mut ws, "l4Book", "update", 11, Some(11)).await;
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
    book_frame(&mut ws, "l4Book", "snapshot", 20, None).await;
    assert!(matches!(next_event(&mut stream).await, Event::Data {data,..} if data["u"] == 20));
    stream.close().await;
}

#[tokio::test]
async fn slow_consumer_sees_disconnect_before_fresh_book() {
    let (listener, mut stream) = mock_stream(Subscription::l2_book("BTC-USD").unwrap()).await;
    let params = json!({"channel":"l2Book","symbol":"BTC-USD"});
    let mut ws = accept_subscription(&listener, &params).await;
    assert!(matches!(next_event(&mut stream).await, Event::Connected));
    for id in 1..=129 {
        book_frame(&mut ws, "l2Book", "snapshot", id, None).await;
    }
    // Wait for the new connection without polling the stream, then resume the consumer.
    let mut recovered = accept_subscription(&listener, &params).await;
    book_frame(&mut recovered, "l2Book", "snapshot", 500, None).await;
    assert!(
        matches!(next_event(&mut stream).await, Event::Disconnected { reason }
        if reason.contains("consumer lagged") && reason.contains("buffer full"))
    );
    assert!(matches!(next_event(&mut stream).await, Event::Recovered));
    assert!(
        matches!(next_event(&mut stream).await, Event::Data {kind, data, ..}
        if kind == "snapshot" && data["u"] == 500)
    );
    stream.close().await;
}

#[tokio::test]
async fn unsupported_depth_types_require_a_new_snapshot() {
    for (channel, name, kind) in [
        (Channel::L2Book, "l2Book", "update"),
        (Channel::L2Book, "l2Book", "future"),
        (Channel::L4Book, "l4Book", "future"),
    ] {
        let request = Subscription::new(
            channel,
            serde_json::from_value(json!({"symbol":"BTC-USD"})).unwrap(),
        )
        .unwrap();
        let params = json!({"channel":name,"symbol":"BTC-USD"});
        let (listener, mut stream) = mock_stream(request).await;
        let mut ws = accept_subscription(&listener, &params).await;
        assert!(matches!(next_event(&mut stream).await, Event::Connected));
        book_frame(&mut ws, name, "snapshot", 1, None).await;
        assert!(matches!(next_event(&mut stream).await, Event::Data { .. }));
        book_frame(&mut ws, name, kind, 2, Some(2)).await;
        assert!(
            matches!(next_event(&mut stream).await, Event::Disconnected {reason}
            if reason.contains(name) && reason.contains(kind))
        );
        let mut ws = accept_subscription(&listener, &params).await;
        book_frame(&mut ws, name, "snapshot", 10, None).await;
        assert!(matches!(next_event(&mut stream).await, Event::Recovered));
        assert!(
            matches!(next_event(&mut stream).await, Event::Data {data, kind, ..}
            if kind == "snapshot" && data["u"] == 10)
        );
        stream.close().await;
    }
}

async fn reject_upgrade_429(listener: &TcpListener) {
    use http_body_util::Full;
    use hyper::{Response, StatusCode, body::Bytes};

    let (io, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
        .await
        .unwrap()
        .unwrap();
    tokio::spawn(async move {
        let handler = service_fn(|_| async {
            let response = Response::builder()
                .status(StatusCode::TOO_MANY_REQUESTS)
                .body(Full::new(Bytes::from_static(
                    br#"{"code":429,"message":"Too many connections"}"#,
                )))
                .unwrap();
            Ok::<_, hyper::Error>(response)
        });
        let _ = hyper::server::conn::http1::Builder::new()
            .serve_connection(TokioIo::new(io), handler)
            .await;
    });
}

// Verify HTTP 429 upgrade rejections back off exponentially from 5s and recover once upgraded.
#[tokio::test]
async fn http_429_upgrade_surfaces_rate_limit_and_backs_off_exponentially() {
    let params = json!({"channel":"l2Book","symbol":"BTC-USD"});
    let (listener, mut stream) = mock_stream(Subscription::l2_book("BTC-USD").unwrap()).await;

    // First HTTP 429 surfaces 429 and sleeps at least 5s before retrying.
    reject_upgrade_429(&listener).await;
    assert!(
        matches!(next_event(&mut stream).await, Event::Disconnected { reason } if reason.contains("HTTP 429"))
    );
    elapse(4).await;
    assert!(
        tokio::time::timeout(Duration::from_millis(50), listener.accept())
            .await
            .is_err()
    );

    // Second HTTP 429 grows the rate-limit backoff exponentially (>= 7.5s).
    elapse(2).await;
    reject_upgrade_429(&listener).await;
    assert!(
        matches!(next_event(&mut stream).await, Event::Disconnected { reason } if reason.contains("HTTP 429"))
    );
    elapse(7).await;
    assert!(
        tokio::time::timeout(Duration::from_millis(50), listener.accept())
            .await
            .is_err()
    );

    // Third attempt upgrades and recovers cleanly.
    elapse(4).await;
    let _ws = accept_subscription(&listener, &params).await;
    assert!(matches!(next_event(&mut stream).await, Event::Recovered));
    stream.close().await;
}
