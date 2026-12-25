use super::account::{
    WsPerpsAccountUpdate, WsPerpsOrderUpdate, WsSpotAccountUpdate, WsSpotOrderUpdate,
    WsUserLiquidation, WsUserPerpsTrade, WsUserSpotTrade,
};
use super::market::{
    Candle, WsBookTicker, WsCoinPrice, WsDepthSnapshot, WsDepthUpdate, WsMarkPrice, WsMiniTicker,
    WsTicker, WsTrade,
};

use crate::{Error, Market, Result};

use serde::Serialize;
use serde_json::Value;

/// A decoded push payload. Related single-market and all-market channels share the same element types.
#[derive(Debug)]
#[non_exhaustive]
pub enum StreamData {
    Tickers(Vec<WsTicker>),
    MiniTickers(Vec<WsMiniTicker>),
    BookTickers(Vec<WsBookTicker>),
    MarkPrices(Vec<WsMarkPrice>),
    CoinPrices(Vec<WsCoinPrice>),
    DepthSnapshot(WsDepthSnapshot),
    DepthUpdate(WsDepthUpdate),
    Candle(Candle),
    Trades(Vec<WsTrade>),
    SpotAccountState(Box<crate::trading::models::snapshot::SpotAccountState>),
    PerpsAccountState(Box<crate::trading::models::snapshot::PerpsAccountState>),
    SpotAccountUpdate(WsSpotAccountUpdate),
    PerpsAccountUpdate(WsPerpsAccountUpdate),
    SpotAccountOrders(Vec<WsSpotOrderUpdate>),
    PerpsAccountOrders(Vec<WsPerpsOrderUpdate>),
    SpotAccountTrades(Vec<WsUserSpotTrade>),
    PerpsAccountTrades(Vec<WsUserPerpsTrade>),
    Liquidation(WsUserLiquidation),
    /// The gateway can introduce channels, message kinds and account event variants.
    Unknown(serde_json::Value),
}

impl StreamData {
    pub(crate) fn decode(
        market: crate::Market,
        channel: &str,
        kind: &str,
        data: serde_json::Value,
    ) -> crate::Result<Self> {
        use crate::Market::{Perps, Spot};

        if !matches!(kind, "snapshot" | "update") {
            return Ok(Self::Unknown(data));
        }

        fn parse<T: serde::de::DeserializeOwned>(
            data: serde_json::Value,
            channel: &str,
        ) -> crate::Result<T> {
            serde_json::from_value(data).map_err(|err| {
                crate::Error::new(
                    crate::ErrorKind::DecodeFailed,
                    format!("invalid {channel} payload: {err}"),
                )
            })
        }

        Ok(match (channel, market) {
            ("ticker" | "allTicker", _) => Self::Tickers(parse(data, channel)?),
            ("miniTicker" | "allMiniTicker", _) => Self::MiniTickers(parse(data, channel)?),
            ("bookTicker" | "allBookTicker", _) => Self::BookTickers(parse(data, channel)?),
            ("markPrice" | "allMarkPrice", _) => Self::MarkPrices(parse(data, channel)?),
            ("coinPrice" | "allCoinPrice", _) => Self::CoinPrices(parse(data, channel)?),
            ("l2Book" | "l4Book", _) if kind == "snapshot" => {
                Self::DepthSnapshot(parse(data, channel)?)
            }
            ("l4Book", _) if kind == "update" => Self::DepthUpdate(parse(data, channel)?),
            ("candle", _) => Self::Candle(parse(data, channel)?),
            ("trade", _) => Self::Trades(parse(data, channel)?),
            ("accountState", Spot) => Self::SpotAccountState(parse(data, channel)?),
            ("accountState", Perps) => Self::PerpsAccountState(parse(data, channel)?),
            ("accountUpdate", Spot) => Self::SpotAccountUpdate(parse(data, channel)?),
            ("accountUpdate", Perps) => Self::PerpsAccountUpdate(parse(data, channel)?),
            ("accountOrderUpdate", Spot) => Self::SpotAccountOrders(parse(data, channel)?),
            ("accountOrderUpdate", Perps) => Self::PerpsAccountOrders(parse(data, channel)?),
            ("accountTrade", Spot) => Self::SpotAccountTrades(parse(data, channel)?),
            ("accountTrade", Perps) => Self::PerpsAccountTrades(parse(data, channel)?),
            ("accountEvent", _) if data["type"] == "liquidation" => {
                Self::Liquidation(parse(data, channel)?)
            }
            _ => Self::Unknown(data),
        })
    }
}

/// A stream event with its original gateway payload.
#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Event {
    Connected,
    Disconnected {
        reason: String,
    },
    Recovered,
    Gap {
        expected: Option<u64>,
        received: Option<u64>,
    },
    Data {
        channel: String,
        kind: String,
        data: Value,
    },
    Error {
        error: Error,
    },
}

/// A stream event decoded for the subscription's market.
#[derive(Debug)]
#[non_exhaustive]
pub enum TypedEvent {
    Connected,
    Disconnected {
        reason: String,
    },
    Recovered,
    Gap {
        expected: Option<u64>,
        received: Option<u64>,
    },
    Data {
        channel: String,
        kind: String,
        data: StreamData,
    },
    Error {
        error: Error,
    },
}

impl Event {
    pub(super) fn into_typed(self, market: Market) -> Result<TypedEvent> {
        Ok(match self {
            Self::Connected => TypedEvent::Connected,
            Self::Recovered => TypedEvent::Recovered,
            Self::Disconnected { reason } => TypedEvent::Disconnected { reason },
            Self::Gap { expected, received } => TypedEvent::Gap { expected, received },
            Self::Error { error } => TypedEvent::Error { error },
            Self::Data {
                channel,
                kind,
                data,
            } => {
                let data = StreamData::decode(market, &channel, &kind, data)?;
                TypedEvent::Data {
                    channel,
                    kind,
                    data,
                }
            }
        })
    }

    /// For live subscriptions prefer [super::EventStream::next_typed].
    /// Decode market or user data using the market selected at subscription time.
    /// Lifecycle events return `None`. The original `data` remains available on this event.
    pub fn typed_data(&self, market: Market) -> Result<Option<StreamData>> {
        match self {
            Self::Data {
                channel,
                kind,
                data,
            } => StreamData::decode(market, channel, kind, data.clone()).map(Some),
            _ => Ok(None),
        }
    }
}
