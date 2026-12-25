use super::{Channel, Subscription, market, socket_error};

use crate::{Error, ErrorKind, Result};

use serde::Deserialize;
use serde_json::Value;

pub(super) struct DepthStream<'a> {
    channel: Channel,
    symbol: &'a str,
    last_update: Option<u64>,
}

pub(super) enum DepthFrame {
    Deliver,
    Stale,
    Gap {
        expected: Option<u64>,
        received: Option<u64>,
    },
}

impl<'a> DepthStream<'a> {
    pub(super) fn from_request(request: &'a Subscription) -> Option<Self> {
        if !matches!(request.channel, Channel::L2Book | Channel::L4Book) {
            return None;
        }
        Some(Self {
            channel: request.channel,
            symbol: request.params["symbol"]
                .as_str()
                .expect("validated depth subscription"),
            last_update: None,
        })
    }

    pub(super) fn validate(
        &mut self,
        channel: Option<&str>,
        kind: &str,
        data: &Value,
    ) -> Result<DepthFrame> {
        if channel != Some(self.channel.name())
            || !data["s"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case(self.symbol))
        {
            return Err(socket_error(
                "book channel or symbol does not match subscription",
            ));
        }
        match kind {
            "snapshot" if matches!(self.channel, Channel::L4Book) => {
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
            "update" if matches!(self.channel, Channel::L4Book) => {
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
                    self.channel.name()
                )));
            }
        }
        Ok(DepthFrame::Deliver)
    }
}
