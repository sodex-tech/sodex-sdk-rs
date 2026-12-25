//! Trading stream subscriptions with explicit connection and recovery events.
use crate::{Error, ErrorKind, Market, NetworkConfig, Result};

use futures::{Sink, SinkExt, StreamExt};
use serde_json::Value;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until};
use tokio_util::sync::CancellationToken;
use url::Url;
use yawc::{Frame, OpCode, WebSocket, WebSocketError};

mod ack;
mod depth;
mod subscription;

pub mod account;
pub mod market;
pub mod message;

use ack::PendingAcks;
use depth::{DepthFrame, DepthStream};
pub use message::{Event, TypedEvent};
pub use subscription::{Channel, Subscription};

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
            return Err(subscription::invalid(
                "subscription requires perpetual futures",
            ));
        }
        // The public channel can be reassigned after the request has been built.
        request.validate()?;
        let command = request.encode_subscribe_command()?;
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
                () = run(url, request, command, sender) => {}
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

async fn run(url: Url, request: Subscription, command: String, sender: EventSender) {
    let command = Frame::text(command);
    let mut recover_on_ack = false;
    let mut delay = Duration::from_secs(1);
    loop {
        let result = connection(
            &url,
            &request,
            &command,
            &sender,
            recover_on_ack,
            &mut delay,
        )
        .await;
        match result {
            Err(error) if error.kind == ErrorKind::BusinessRejected => {
                let _ = sender.push(Event::Error { error });
                return;
            }
            Err(error) => {
                recover_on_ack = true;
                let backoff = next_backoff(&mut delay, error.retry_after_seconds);
                let reconnect_at = Instant::now() + backoff;
                let _ = sender.push(Event::Disconnected {
                    reason: error.message,
                });
                sleep_until(reconnect_at).await;
            }
            Ok(()) => return,
        }
    }
}

async fn connection(
    url: &Url,
    request: &Subscription,
    command: &Frame,
    sender: &EventSender,
    recover_on_ack: bool,
    delay: &mut Duration,
) -> Result<()> {
    const IDLE: Duration = Duration::from_secs(20);
    let mut socket = tokio::time::timeout(CONNECT_TIMEOUT, WebSocket::connect(url.clone()))
        .await
        .map_err(|_| socket_error("WebSocket connection timed out"))?
        .map_err(handshake_error)?;
    send_frame(
        &mut socket,
        command.clone(),
        "subscription could not be sent",
    )
    .await?;

    let mut depth = DepthStream::from_request(request);
    let mut pending = PendingAcks::new(request);
    let ack_deadline = Instant::now() + IDLE;
    let mut pong_deadline = None;
    loop {
        let deadline = if pending.is_complete() {
            pong_deadline.unwrap_or_else(|| Instant::now() + IDLE)
        } else {
            ack_deadline
        };
        let frame = tokio::select! {
            // Enforce the outstanding deadline even when frames are already buffered.
            biased;
            () = sleep_until(deadline) => {
                if !pending.is_complete() {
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
            match op {
                "pong" => pong_deadline = None,
                "subscribe" => {
                    if message["success"].as_bool() != Some(true) {
                        return Err(subscribe_rejection(&message));
                    }
                    if pending.acknowledge(&message) {
                        let event = if recover_on_ack {
                            Event::Recovered
                        } else {
                            Event::Connected
                        };
                        *delay = Duration::from_secs(1);
                        sender.push(event)?;
                    }
                }
                "error" => return Err(gateway_error(&message)),
                _ => {}
            }
            continue;
        }
        if !pending.is_complete() {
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

fn subscribe_rejection(message: &Value) -> Error {
    let detail = message["error"]
        .as_str()
        .unwrap_or("gateway rejected subscription");
    // A failed market state read can succeed on retry with the same request.
    if detail.to_ascii_lowercase().contains("state unavailable") {
        socket_error(detail)
    } else {
        Error::new(ErrorKind::BusinessRejected, detail)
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

fn gateway_error(message: &Value) -> Error {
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
    error
}

// Note: yawc 0.5.0 exposes WebSocketError::InvalidStatusCode(u16) without HTTP response headers,
// so HTTP 429 enforces a 5s floor with exponential backoff.
fn handshake_error(error: WebSocketError) -> Error {
    let WebSocketError::InvalidStatusCode(status) = error else {
        return socket_error("WebSocket connection failed");
    };
    let kind = match status {
        // Retrying cannot fix a bad upgrade request, denied access, or a missing endpoint.
        400 | 403 | 404 => ErrorKind::BusinessRejected,
        _ => ErrorKind::ConnectionFailed,
    };
    let mut error = Error::new(kind, format!("WebSocket handshake returned HTTP {status}"))
        .with_http_status(status);
    if status == 429 {
        error.retry_after_seconds = Some(RATE_LIMIT_RETRY_AFTER_SECONDS);
    }
    error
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
        ErrorKind, MAX_RATE_LIMIT_BACKOFF, RATE_LIMIT_RETRY_AFTER_SECONDS, handshake_error,
        next_backoff,
    };

    use std::time::Duration;

    // Validates that HTTP 429 handshake rejections preserve http_status=429 and a non-zero
    // retry_after_seconds floor while other status codes preserve their numeric HTTP status.
    #[test]
    fn connect_error_preserves_http_429_and_upgrade_status() {
        let limited = handshake_error(yawc::WebSocketError::InvalidStatusCode(429));
        assert_eq!(limited.kind, ErrorKind::ConnectionFailed);
        assert_eq!(limited.http_status, Some(429));
        assert_eq!(
            limited.retry_after_seconds,
            Some(RATE_LIMIT_RETRY_AFTER_SECONDS)
        );
        assert!(limited.message.contains("429"));

        let unavailable = handshake_error(yawc::WebSocketError::InvalidStatusCode(503));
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
