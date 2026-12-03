//! Trading stream subscriptions with explicit connection and recovery events.
use crate::{Error, ErrorKind, Market, NetworkConfig, Result};

use futures::{SinkExt, StreamExt};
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
        let mut backoff = jittered(delay);
        match result {
            Err(error) if error.kind == ErrorKind::BusinessRejected => {
                let _ = sender.push(Event::Error { error });
                return;
            }
            Err(error) => {
                if let Some(seconds) = error.retry_after_seconds {
                    recover_on_ack = true;
                    let jitter = delay - backoff;
                    backoff = backoff.max(Duration::from_secs(seconds) + jitter);
                }
                let _ = sender.push(Event::Disconnected {
                    reason: error.message,
                });
            }
            Ok(()) => return,
        }
        tokio::time::sleep(backoff).await;
        delay = (delay * 2).min(Duration::from_secs(15));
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
    let mut socket = tokio::time::timeout(Duration::from_secs(10), WebSocket::connect(url.clone()))
        .await
        .map_err(|_| socket_error("WebSocket connection timed out"))?
        .map_err(|_| socket_error("WebSocket connection failed"))?;
    socket
        .send(Frame::text(
            json!({"op":"subscribe", "params":request}).to_string(),
        ))
        .await
        .map_err(|_| socket_error("subscription could not be sent"))?;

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
                socket.send(Frame::text(r#"{"op":"ping"}"#)).await
                    .map_err(|_| socket_error("WebSocket ping failed"))?;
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
                error.retry_after_seconds = Some(5);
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
