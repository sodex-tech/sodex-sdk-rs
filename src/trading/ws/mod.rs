//! Trading stream subscriptions with explicit connection and recovery events.
use crate::{Error, ErrorKind, Market, NetworkConfig, Result};

use futures::{Sink, SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until};
use tokio_util::sync::CancellationToken;
use url::Url;
use yawc::{Frame, OpCode, WebSocket};

pub mod account;
pub mod market;
pub mod message;

pub use message::{Event, TypedEvent};

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub enum Channel {
    Ticker,
    AllTicker,
    MiniTicker,
    AllMiniTicker,
    BookTicker,
    AllBookTicker,
    MarkPrice,
    AllMarkPrice,
    CoinPrice,
    AllCoinPrice,
    L2Book,
    L4Book,
    Candle,
    Trade,
    AccountState,
    AccountUpdate,
    AccountOrderUpdate,
    AccountTrade,
    AccountEvent,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Subscription {
    pub channel: Channel,
    #[serde(flatten)]
    params: Map<String, Value>,
}

impl Subscription {
    pub fn new(channel: Channel, params: Map<String, Value>) -> Result<Self> {
        if params.contains_key("channel") {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "channel belongs outside the subscription parameters",
            ));
        }
        Ok(Self { channel, params })
    }

    pub fn trades(symbols: &[&str]) -> Result<Self> {
        let params = Map::from_iter([("symbols".into(), json!(symbols))]);
        Self::new(Channel::Trade, params)
    }

    pub fn l2_book(symbol: &str) -> Result<Self> {
        let params = Map::from_iter([("symbol".into(), json!(symbol))]);
        Self::new(Channel::L2Book, params)
    }
}

const BUFFER_CAPACITY: usize = 128;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const RATE_LIMIT_RETRY_AFTER_SECONDS: u64 = 5;
const MAX_BACKOFF: Duration = Duration::from_secs(15);
const MAX_RATE_LIMIT_BACKOFF: Duration = Duration::from_secs(30);

struct EventSender {
    queue: Arc<Mutex<VecDeque<Event>>>,
    // A single pending wakeup covers all buffered events. Dropping the sender signals EOF.
    wake: mpsc::Sender<()>,
}

impl EventSender {
    fn push(&self, event: Event) -> Result<()> {
        let mut queue = self.queue.lock().expect("event queue poisoned");
        if queue.len() == BUFFER_CAPACITY {
            queue.retain(|event| !matches!(event, Event::Data { .. }));
            if matches!(event, Event::Data { .. }) {
                return Err(socket_error("consumer lagged; stream buffer full"));
            }
            // A paused consumer can also accumulate more than 128 lifecycle transitions.
            if queue.len() == BUFFER_CAPACITY {
                queue.pop_front();
            }
        }
        queue.push_back(event);
        let _ = self.wake.try_send(());
        Ok(())
    }
}

pub struct EventStream {
    market: Market,
    queue: Arc<Mutex<VecDeque<Event>>>,
    receiver: mpsc::Receiver<()>,
    stop: CancellationToken,
    worker: Option<tokio::task::JoinHandle<()>>,
}

impl EventStream {
    pub fn subscribe(
        config: &NetworkConfig,
        market: Market,
        request: Subscription,
    ) -> Result<Self> {
        use Channel::*;
        if market == Market::Spot
            && matches!(
                request.channel,
                MarkPrice | AllMarkPrice | CoinPrice | AllCoinPrice | AccountEvent
            )
        {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "subscription requires perpetual futures",
            ));
        }
        if matches!(request.channel, Channel::L2Book | Channel::L4Book)
            && request
                .params
                .get("symbol")
                .and_then(Value::as_str)
                .is_none_or(|s| s.trim().is_empty())
        {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "depth subscriptions require a symbol",
            ));
        }
        let runtime = tokio::runtime::Handle::try_current().map_err(|_| {
            Error::new(
                ErrorKind::MissingConfiguration,
                "subscription requires an active Tokio runtime",
            )
        })?;
        let (wake, receiver) = mpsc::channel(1);
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let sender = EventSender {
            queue: queue.clone(),
            wake,
        };
        let stop = CancellationToken::new();
        let shutdown = stop.clone();
        let url = config.websocket(market);
        let worker = runtime.spawn(async move {
            tokio::select! {
                () = shutdown.cancelled() => {}
                () = run(url, request, sender) => {}
            }
        });
        Ok(Self {
            market,
            queue,
            receiver,
            stop,
            worker: Some(worker),
        })
    }

    pub async fn next(&mut self) -> Option<Event> {
        loop {
            if let Some(event) = self.queue.lock().expect("event queue poisoned").pop_front() {
                return Some(event);
            }
            self.receiver.recv().await?;
        }
    }

    /// Receive lifecycle events and decode data using this subscription's market.
    /// A malformed L4 book frame forces a reconnect and fresh snapshot.
    pub async fn next_typed(&mut self) -> Result<Option<TypedEvent>> {
        self.next()
            .await
            .map(|event| event.into_typed(self.market))
            .transpose()
    }

    pub async fn close(mut self) {
        self.stop.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.await;
        }
    }
}

impl Drop for EventStream {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

async fn run(url: Url, request: Subscription, sender: EventSender) {
    let mut recover_on_ack = false;
    let mut delay = Duration::from_secs(1);
    loop {
        let result = connection(&url, &request, &sender, &mut recover_on_ack, &mut delay).await;
        match result {
            Err(error) if error.kind == ErrorKind::BusinessRejected => {
                let _ = sender.push(Event::Error { error });
                return;
            }
            Err(error) => {
                if error.retry_after_seconds.is_some() {
                    recover_on_ack = true;
                }
                let backoff = next_backoff(&mut delay, error.retry_after_seconds);
                let sleep = tokio::time::sleep(backoff);
                let _ = sender.push(Event::Disconnected {
                    reason: error.message,
                });
                sleep.await;
            }
            Ok(()) => return,
        }
    }
}

async fn connection(
    url: &Url,
    request: &Subscription,
    sender: &EventSender,
    recover_on_ack: &mut bool,
    delay: &mut Duration,
) -> Result<()> {
    const IDLE: Duration = Duration::from_secs(20);
    let mut socket = tokio::time::timeout(CONNECT_TIMEOUT, WebSocket::connect(url.clone()))
        .await
        .map_err(|_| socket_error("WebSocket connection timed out"))?
        .map_err(map_connect_error)?;
    send_frame(
        &mut socket,
        Frame::text(json!({"op":"subscribe", "params":request}).to_string()),
        "subscription could not be sent",
    )
    .await?;

    let mut depth = DepthStream::from_request(request);
    let mut acknowledged = false;
    let ack_deadline = Instant::now() + IDLE;
    let mut pong_deadline = None;
    loop {
        let deadline = if acknowledged {
            pong_deadline.unwrap_or_else(|| Instant::now() + IDLE)
        } else {
            ack_deadline
        };
        let frame = tokio::select! {
            // Enforce the outstanding deadline even when frames are already buffered.
            biased;
            () = sleep_until(deadline) => {
                if !acknowledged {
                    return Err(socket_error("subscription acknowledgement timed out"));
                }
                if pong_deadline.is_some() {
                    return Err(socket_error("WebSocket pong timed out"));
                }
                send_frame(
                    &mut socket,
                    Frame::text(r#"{"op":"ping"}"#),
                    "WebSocket ping failed",
                )
                .await?;
                pong_deadline = Some(Instant::now() + IDLE);
                continue;
            }
            frame = socket.next() => frame.ok_or_else(|| socket_error("WebSocket closed"))?,
        };
        if frame.opcode() == OpCode::Close {
            return Err(socket_error("WebSocket closed"));
        }
        if frame.opcode() != OpCode::Text {
            continue;
        }
        let mut message: Value = serde_json::from_slice(frame.payload())
            .map_err(|_| Error::new(ErrorKind::DecodeFailed, "invalid WebSocket JSON"))?;
        if let Some(op) = message.get("op").and_then(Value::as_str) {
            match control(op, &message)? {
                Control::Pong => pong_deadline = None,
                Control::Acknowledged if !acknowledged => {
                    let event = if *recover_on_ack {
                        Event::Recovered
                    } else {
                        Event::Connected
                    };
                    acknowledged = true;
                    *recover_on_ack = true;
                    *delay = Duration::from_secs(1);
                    sender.push(event)?;
                }
                _ => {}
            }
            continue;
        }
        if !acknowledged {
            return Err(Error::new(
                ErrorKind::DecodeFailed,
                "received stream data before subscription acknowledgement",
            ));
        }
        let data = message
            .get_mut("data")
            .map(Value::take)
            .unwrap_or(Value::Null);
        let channel = message.get("channel").and_then(Value::as_str);
        let kind = message.get("type").and_then(Value::as_str);
        if let Some(depth) = &mut depth {
            let kind = kind.ok_or_else(|| socket_error("book frame requires a string type"))?;
            match depth.validate(channel, kind, &data)? {
                DepthFrame::Deliver => {}
                DepthFrame::Stale => continue,
                DepthFrame::Gap { expected, received } => {
                    sender.push(Event::Gap { expected, received })?;
                    return Err(socket_error(
                        "book continuity lost; waiting for fresh snapshot",
                    ));
                }
            }
        }
        let channel = channel.ok_or_else(|| {
            Error::new(ErrorKind::DecodeFailed, "WebSocket message has no channel")
        })?;
        let event = Event::Data {
            channel: channel.to_owned(),
            kind: kind.unwrap_or("update").to_owned(),
            data,
        };
        sender.push(event)?;
    }
}

/// Maps `yawc` handshake failures while preserving HTTP status codes.
/// Note: `yawc 0.5.0` exposes `WebSocketError::InvalidStatusCode(u16)` without HTTP
/// response headers, so HTTP 429 enforces a 5s floor with exponential backoff.
fn map_connect_error(error: yawc::WebSocketError) -> Error {
    match error {
        yawc::WebSocketError::InvalidStatusCode(429) => {
            let mut err = Error::new(
                ErrorKind::ConnectionFailed,
                "WebSocket upgrade rejected with HTTP 429 (rate limited)",
            )
            .with_http_status(429);
            err.retry_after_seconds = Some(RATE_LIMIT_RETRY_AFTER_SECONDS);
            err
        }
        yawc::WebSocketError::InvalidStatusCode(status) => Error::new(
            ErrorKind::ConnectionFailed,
            format!("WebSocket upgrade rejected with HTTP {status}"),
        )
        .with_http_status(status),
        _ => socket_error("WebSocket connection failed"),
    }
}

async fn send_frame<S>(socket: &mut S, frame: Frame, context: &str) -> Result<()>
where
    S: Sink<Frame, Error = yawc::WebSocketError> + Unpin,
{
    tokio::time::timeout(WRITE_TIMEOUT, socket.send(frame))
        .await
        .map_err(|_| socket_error(&format!("{context} timed out")))?
        .map_err(|_| socket_error(context))
}

enum Control {
    Acknowledged,
    Pong,
    Other,
}

fn control(op: &str, message: &Value) -> Result<Control> {
    match op {
        "pong" => Ok(Control::Pong),
        "subscribe" if message["success"].as_bool() == Some(true) => Ok(Control::Acknowledged),
        "subscribe" => Err(Error::new(
            ErrorKind::BusinessRejected,
            message["error"]
                .as_str()
                .unwrap_or("gateway rejected subscription"),
        )),
        "error" => {
            let detail = message["error"]
                .as_str()
                .unwrap_or("WebSocket request failed");
            let code = message["code"].as_str().unwrap_or("unknown");
            let kind = if matches!(code, "-32603" | "429") {
                ErrorKind::ConnectionFailed
            } else {
                ErrorKind::BusinessRejected
            };
            let mut error = Error::new(kind, format!("WebSocket error {code}: {detail}"));
            if code == "429" {
                error.http_status = Some(429);
                error.retry_after_seconds = Some(RATE_LIMIT_RETRY_AFTER_SECONDS);
            }
            Err(error)
        }
        _ => Ok(Control::Other),
    }
}

struct DepthStream<'a> {
    channel: &'static str,
    symbol: &'a str,
    last_update: Option<u64>,
}

enum DepthFrame {
    Deliver,
    Stale,
    Gap {
        expected: Option<u64>,
        received: Option<u64>,
    },
}

impl<'a> DepthStream<'a> {
    fn from_request(request: &'a Subscription) -> Option<Self> {
        let channel = match request.channel {
            Channel::L2Book => "l2Book",
            Channel::L4Book => "l4Book",
            _ => return None,
        };
        Some(Self {
            channel,
            symbol: request.params["symbol"]
                .as_str()
                .expect("validated depth subscription"),
            last_update: None,
        })
    }

    fn validate(&mut self, channel: Option<&str>, kind: &str, data: &Value) -> Result<DepthFrame> {
        if channel != Some(self.channel)
            || !data["s"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case(self.symbol))
        {
            return Err(socket_error(
                "book channel or symbol does not match subscription",
            ));
        }
        match kind {
            "snapshot" if self.channel == "l4Book" => {
                let snapshot = market::WsDepthSnapshot::deserialize(data)
                    .map_err(|e| socket_error(&format!("invalid L4 snapshot: {e}")))?;
                self.last_update = Some(snapshot.depth_snapshot.update_id);
            }
            "snapshot" if data["u"].as_u64().is_none() => {
                return Err(Error::new(
                    ErrorKind::DecodeFailed,
                    "book snapshot is missing an update ID",
                ));
            }
            "update" if self.channel == "l4Book" => {
                let last = data["u"].as_u64();
                if last
                    .zip(self.last_update)
                    .is_some_and(|(end, previous)| end <= previous)
                {
                    return Ok(DepthFrame::Stale);
                }
                let first = data["U"].as_u64();
                let expected = self.last_update.and_then(|id| id.checked_add(1));
                if first != expected || first.zip(last).is_none_or(|(start, end)| start > end) {
                    return Ok(DepthFrame::Gap {
                        expected,
                        received: first,
                    });
                }
                market::WsDepthUpdate::deserialize(data)
                    .map_err(|e| socket_error(&format!("invalid L4 update: {e}")))?;
                self.last_update = last;
            }
            "snapshot" => {}
            _ => {
                return Err(socket_error(&format!(
                    "unsupported {} frame type: {kind}",
                    self.channel
                )));
            }
        }
        Ok(DepthFrame::Deliver)
    }
}

fn next_backoff(delay: &mut Duration, retry_after_seconds: Option<u64>) -> Duration {
    let jittered_delay = jittered(*delay);
    match retry_after_seconds {
        Some(seconds) => {
            let floor = Duration::from_secs(seconds);
            let jitter = *delay - jittered_delay;
            let backoff = jittered_delay.max(floor + jitter);
            *delay = ((*delay).max(floor) * 2).min(MAX_RATE_LIMIT_BACKOFF);
            backoff
        }
        None => {
            *delay = (*delay * 2).min(MAX_BACKOFF);
            jittered_delay
        }
    }
}

fn jittered(delay: Duration) -> Duration {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos();
    delay * (75 + nanos % 26) / 100
}

fn socket_error(reason: &str) -> Error {
    Error::new(ErrorKind::ConnectionFailed, reason)
}

#[cfg(test)]
mod tests {
    use super::{
        ErrorKind, MAX_RATE_LIMIT_BACKOFF, RATE_LIMIT_RETRY_AFTER_SECONDS, map_connect_error,
        next_backoff,
    };

    use std::time::Duration;

    // Validates that HTTP 429 handshake rejections preserve http_status=429 and a non-zero
    // retry_after_seconds floor while other status codes preserve their numeric HTTP status.
    #[test]
    fn connect_error_preserves_http_429_and_upgrade_status() {
        let limited = map_connect_error(yawc::WebSocketError::InvalidStatusCode(429));
        assert_eq!(limited.kind, ErrorKind::ConnectionFailed);
        assert_eq!(limited.http_status, Some(429));
        assert_eq!(
            limited.retry_after_seconds,
            Some(RATE_LIMIT_RETRY_AFTER_SECONDS)
        );
        assert!(limited.message.contains("429"));

        let unavailable = map_connect_error(yawc::WebSocketError::InvalidStatusCode(503));
        assert_eq!(unavailable.kind, ErrorKind::ConnectionFailed);
        assert_eq!(unavailable.http_status, Some(503));
        assert_eq!(unavailable.retry_after_seconds, None);
        assert!(unavailable.message.contains("503"));
    }

    // Validates that repeated rate-limited retries start above the 5s floor and grow
    // exponentially up to the rate-limit backoff cap.
    #[test]
    fn rate_limit_backoff_respects_floor_and_grows_exponentially() {
        let mut delay = Duration::from_secs(1);
        let first = next_backoff(&mut delay, Some(RATE_LIMIT_RETRY_AFTER_SECONDS));
        assert!(first >= Duration::from_secs(RATE_LIMIT_RETRY_AFTER_SECONDS));
        assert_eq!(delay, Duration::from_secs(10));

        let second = next_backoff(&mut delay, Some(RATE_LIMIT_RETRY_AFTER_SECONDS));
        assert!(second >= Duration::from_millis(7500));
        assert_eq!(delay, Duration::from_secs(20));

        let third = next_backoff(&mut delay, Some(RATE_LIMIT_RETRY_AFTER_SECONDS));
        assert!(third >= Duration::from_secs(15));
        assert_eq!(delay, MAX_RATE_LIMIT_BACKOFF);
    }
}
