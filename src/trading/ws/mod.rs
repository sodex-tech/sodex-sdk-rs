//! Trading stream subscriptions with explicit connection and recovery events.
use crate::{Error, ErrorKind, Market, NetworkConfig, Result};

use futures::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::time::Duration;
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

pub struct EventStream {
    market: Market,
    receiver: mpsc::Receiver<Event>,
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
        let runtime = tokio::runtime::Handle::try_current().map_err(|_| {
            Error::new(
                ErrorKind::MissingConfiguration,
                "subscription requires an active Tokio runtime",
            )
        })?;
        let (sender, receiver) = mpsc::channel(128);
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
            receiver,
            stop,
            worker: Some(worker),
        })
    }

    pub async fn next(&mut self) -> Option<Event> {
        self.receiver.recv().await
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

async fn run(url: Url, request: Subscription, sender: mpsc::Sender<Event>) {
    let mut connected = false;
    let mut delay = Duration::from_secs(1);
    loop {
        let result = connection(&url, &request, &sender, &mut connected).await;
        match result {
            Err(error) if error.kind == ErrorKind::BusinessRejected => {
                let _ = sender.send(Event::Error { error }).await;
                return;
            }
            Err(error) => {
                if sender
                    .send(Event::Disconnected {
                        reason: error.message,
                    })
                    .await
                    .is_err()
                {
                    return;
                }
            }
            Ok(()) => return,
        }
        tokio::time::sleep(delay).await;
        delay = (delay * 2).min(Duration::from_secs(15));
    }
}

async fn connection(
    url: &Url,
    request: &Subscription,
    sender: &mpsc::Sender<Event>,
    connected: &mut bool,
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

    let mut last_update = None;
    let book_channel = match request.channel {
        Channel::L2Book => Some("l2Book"),
        Channel::L4Book => Some("l4Book"),
        _ => None,
    };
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
        let message: Value = serde_json::from_slice(frame.payload())
            .map_err(|_| Error::new(ErrorKind::DecodeFailed, "invalid WebSocket JSON"))?;
        match message.get("op").and_then(Value::as_str) {
            Some("pong") => {
                pong_deadline = None;
                continue;
            }
            Some("error") => {
                let detail = message["error"]
                    .as_str()
                    .unwrap_or("WebSocket request failed");
                let code = message["code"].as_str().unwrap_or("unknown");
                let kind = if code == "-32603" {
                    ErrorKind::ConnectionFailed
                } else {
                    ErrorKind::BusinessRejected
                };
                return Err(Error::new(
                    kind,
                    format!("WebSocket error {code}: {detail}"),
                ));
            }
            Some("subscribe") => {
                if message.get("success").and_then(Value::as_bool) != Some(true) {
                    return Err(Error::new(
                        ErrorKind::BusinessRejected,
                        message["error"]
                            .as_str()
                            .unwrap_or("gateway rejected subscription"),
                    ));
                }
                if acknowledged {
                    continue;
                }
                let event = if *connected {
                    Event::Recovered
                } else {
                    Event::Connected
                };
                *connected = true;
                acknowledged = true;
                if sender.send(event).await.is_err() {
                    return Ok(());
                }
                continue;
            }
            Some(_) => continue,
            None => {}
        }
        let Some(channel) = message.get("channel").and_then(Value::as_str) else {
            return Err(Error::new(
                ErrorKind::DecodeFailed,
                "WebSocket message has no channel",
            ));
        };
        let kind = message
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("update");
        let data = message.get("data").cloned().unwrap_or(Value::Null);
        if !acknowledged {
            return Err(Error::new(
                ErrorKind::DecodeFailed,
                "received stream data before subscription acknowledgement",
            ));
        }
        if book_channel == Some(channel) && kind == "snapshot" {
            let id = data["u"].as_u64().ok_or_else(|| {
                Error::new(
                    ErrorKind::DecodeFailed,
                    "book snapshot is missing an update ID",
                )
            })?;
            if channel == "l4Book" {
                market::WsDepthSnapshot::deserialize(&data)
                    .map_err(|e| socket_error(&format!("invalid L4 snapshot: {e}")))?;
                last_update = Some(id);
            }
        }
        if book_channel == Some("l4Book") && channel == "l4Book" && kind == "update" {
            let last = data["u"].as_u64();
            if last
                .zip(last_update)
                .is_some_and(|(end, previous)| end <= previous)
            {
                continue;
            }
            let first = data["U"].as_u64();
            let expected = last_update.and_then(|id| id.checked_add(1));
            let contiguous =
                first == expected && first.zip(last).is_some_and(|(start, end)| start <= end);
            if !contiguous {
                if sender
                    .send(Event::Gap {
                        expected,
                        received: first,
                    })
                    .await
                    .is_err()
                {
                    return Ok(());
                }
                return Err(socket_error(
                    "book continuity lost; waiting for fresh snapshot",
                ));
            }
            market::WsDepthUpdate::deserialize(&data)
                .map_err(|e| socket_error(&format!("invalid L4 update: {e}")))?;
            last_update = last;
        }
        let delivery = sender.send(Event::Data {
            channel: channel.to_owned(),
            kind: kind.to_owned(),
            data,
        });
        let delivered = match pong_deadline {
            Some(deadline) => tokio::time::timeout_at(deadline, delivery)
                .await
                .map_err(|_| socket_error("WebSocket pong timed out"))?,
            None => delivery.await,
        };
        if delivered.is_err() {
            return Ok(());
        }
    }
}

fn socket_error(reason: &str) -> Error {
    Error::new(ErrorKind::ConnectionFailed, reason)
}
