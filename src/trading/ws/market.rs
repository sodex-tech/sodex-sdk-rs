use crate::Decimal;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Ticker {
    #[serde(rename = "s")]
    pub symbol: String,
    #[serde(rename = "c")]
    pub close_px: Decimal,
    #[serde(rename = "Q")]
    pub last_sz: Decimal,
    #[serde(rename = "w")]
    pub vwap: Decimal,
    #[serde(rename = "a")]
    pub ask_px: Decimal,
    #[serde(rename = "A")]
    pub ask_sz: Decimal,
    #[serde(rename = "b")]
    pub bid_px: Decimal,
    #[serde(rename = "B")]
    pub bid_sz: Decimal,
    #[serde(rename = "p")]
    pub change: Decimal,
    #[serde(rename = "P")]
    pub change_pct: serde_json::Number,
    #[serde(rename = "o")]
    pub open_px: Decimal,
    #[serde(rename = "h")]
    pub high_px: Decimal,
    #[serde(rename = "l")]
    pub low_px: Decimal,
    #[serde(rename = "v")]
    pub base_volume: Decimal,
    #[serde(rename = "q")]
    pub quote_volume: Decimal,
    #[serde(rename = "O")]
    pub open_time: u64,
    #[serde(rename = "C")]
    pub close_time: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WsTicker {
    #[serde(rename = "E")]
    pub event_time: u64,
    #[serde(flatten)]
    pub ticker: Ticker,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MiniTicker {
    #[serde(rename = "s")]
    pub symbol: String,
    #[serde(rename = "c")]
    pub close_px: Decimal,
    #[serde(rename = "o")]
    pub open_px: Decimal,
    #[serde(rename = "h")]
    pub high_px: Decimal,
    #[serde(rename = "l")]
    pub low_px: Decimal,
    #[serde(rename = "v")]
    pub base_volume: Decimal,
    #[serde(rename = "q")]
    pub quote_volume: Decimal,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WsMiniTicker {
    #[serde(rename = "E")]
    pub event_time: u64,
    #[serde(flatten)]
    pub mini_ticker: MiniTicker,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MarkPrice {
    #[serde(rename = "s")]
    pub symbol: String,
    #[serde(rename = "oi")]
    pub open_interest: Decimal,
    #[serde(rename = "p")]
    pub mark_price: Decimal,
    #[serde(rename = "i")]
    pub index_price: Decimal,
    #[serde(rename = "r")]
    pub funding_rate: Decimal,
    #[serde(rename = "T")]
    pub next_funding_time: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WsMarkPrice {
    #[serde(rename = "E")]
    pub event_time: u64,
    #[serde(flatten)]
    pub mark_price: MarkPrice,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CoinPrice {
    #[serde(rename = "i")]
    pub coin_id: u64,
    #[serde(rename = "a")]
    pub coin: String,
    #[serde(rename = "p")]
    pub price: Decimal,
    #[serde(rename = "mr")]
    pub margin_ratio: Decimal,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WsCoinPrice {
    #[serde(rename = "E")]
    pub event_time: u64,
    #[serde(flatten)]
    pub coin_price: CoinPrice,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Candle {
    #[serde(rename = "t")]
    pub start_timestamp: u64,
    #[serde(rename = "T")]
    pub finish_timestamp: u64,
    #[serde(rename = "s")]
    pub symbol: String,
    #[serde(rename = "i")]
    pub interval: String,
    #[serde(rename = "o")]
    pub open_price: Decimal,
    #[serde(rename = "h")]
    pub high_price: Decimal,
    #[serde(rename = "l")]
    pub low_price: Decimal,
    #[serde(rename = "c")]
    pub close_price: Decimal,
    #[serde(rename = "v")]
    pub base_volume: Decimal,
    #[serde(rename = "q")]
    pub quote_volume: Decimal,
    #[serde(rename = "n")]
    pub trades: u64,
    #[serde(rename = "x")]
    pub closed: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Trade {
    #[serde(rename = "T")]
    pub trade_time: u64,
    #[serde(rename = "t")]
    pub trade_id: u64,
    #[serde(rename = "s")]
    pub symbol: String,
    #[serde(rename = "S")]
    pub side: String,
    #[serde(rename = "p")]
    pub price: Decimal,
    #[serde(rename = "q")]
    pub quantity: Decimal,
    #[serde(rename = "bi")]
    pub buyer: Option<u64>,
    #[serde(rename = "si")]
    pub seller: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WsTrade {
    #[serde(rename = "E")]
    pub event_time: u64,
    #[serde(flatten)]
    pub trade: Trade,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BookTicker {
    #[serde(rename = "s")]
    pub symbol: String,
    #[serde(rename = "u")]
    pub update_id: u64,
    #[serde(rename = "a")]
    pub ask_px: Decimal,
    #[serde(rename = "A")]
    pub ask_sz: Decimal,
    #[serde(rename = "b")]
    pub bid_px: Decimal,
    #[serde(rename = "B")]
    pub bid_sz: Decimal,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WsBookTicker {
    #[serde(rename = "E")]
    pub event_time: u64,
    #[serde(flatten)]
    pub book_ticker: BookTicker,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DepthSnapshot {
    #[serde(rename = "s")]
    pub symbol: String,
    #[serde(rename = "u")]
    pub update_id: u64,
    #[serde(
        rename = "a",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null"
    )]
    pub asks: Vec<(Decimal, Decimal)>,
    #[serde(
        rename = "b",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null"
    )]
    pub bids: Vec<(Decimal, Decimal)>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DepthUpdate {
    #[serde(rename = "s")]
    pub symbol: String,
    #[serde(rename = "U")]
    pub first_update_id: u64,
    #[serde(rename = "u")]
    pub last_update_id: u64,
    #[serde(
        rename = "a",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null"
    )]
    pub asks: Vec<(Decimal, Decimal)>,
    #[serde(
        rename = "b",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null"
    )]
    pub bids: Vec<(Decimal, Decimal)>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WsDepthSnapshot {
    #[serde(rename = "E")]
    pub event_time: u64,
    #[serde(flatten)]
    pub depth_snapshot: DepthSnapshot,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WsDepthUpdate {
    #[serde(rename = "E")]
    pub event_time: u64,
    #[serde(flatten)]
    pub depth_update: DepthUpdate,
}
