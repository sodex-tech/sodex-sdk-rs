use crate::Decimal;
use crate::trading::models::snapshot::{DcaOrder, PerpsOrder, SpotBalance, SpotOrder, TwapOrder};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct UserTrade {
    #[serde(rename = "T")]
    pub trade_time: u64,
    #[serde(rename = "t")]
    pub trade_id: u64,
    #[serde(rename = "s")]
    pub symbol: String,
    #[serde(rename = "i")]
    pub order_id: u64,
    #[serde(rename = "c")]
    pub client_order_id: String,
    #[serde(rename = "S")]
    pub side: String,
    #[serde(rename = "p")]
    pub price: Decimal,
    #[serde(rename = "q")]
    pub quantity: Decimal,
    #[serde(rename = "f")]
    pub fee: Decimal,
    #[serde(rename = "bf", skip_serializing_if = "Option::is_none")]
    pub builder_fee: Option<Decimal>,
    #[serde(rename = "m")]
    pub is_maker: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct UserPerpsTrade {
    #[serde(flatten)]
    pub user_trade: UserTrade,
    #[serde(rename = "d")]
    pub dir: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WsUserSpotTrade {
    #[serde(rename = "E")]
    pub event_time: u64,
    #[serde(flatten)]
    pub user_trade: UserTrade,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WsUserPerpsTrade {
    #[serde(rename = "E")]
    pub event_time: u64,
    #[serde(flatten)]
    pub user_perps_trade: UserPerpsTrade,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WsSpotAccountUpdate {
    #[serde(rename = "E")]
    pub event_time: u64,
    #[serde(rename = "T")]
    pub block_time: Option<u64>,
    #[serde(rename = "h")]
    pub block_height: u64,
    #[serde(
        rename = "B",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null"
    )]
    pub balances: Vec<SpotBalance>,
    #[serde(
        rename = "TO",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null"
    )]
    pub twaps: Vec<TwapOrder>,
    #[serde(
        rename = "DO",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null"
    )]
    pub dcas: Vec<DcaOrder>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WsPerpsAccountUpdate {
    #[serde(rename = "E")]
    pub event_time: u64,
    #[serde(rename = "T")]
    pub block_time: Option<u64>,
    #[serde(rename = "h")]
    pub block_height: u64,
    #[serde(
        rename = "B",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null"
    )]
    pub balances: Vec<PerpsBalanceLite>,
    #[serde(
        rename = "P",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null"
    )]
    pub positions: Vec<PerpsPositionLite>,
    #[serde(
        rename = "TO",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null"
    )]
    pub twaps: Vec<TwapOrder>,
    #[serde(
        rename = "DO",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null"
    )]
    pub dcas: Vec<DcaOrder>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PerpsBalanceLite {
    #[serde(rename = "i")]
    pub coin_id: u64,
    #[serde(rename = "a")]
    pub coin_name: String,
    #[serde(rename = "wb")]
    pub wallet_balance: Decimal,
    #[serde(rename = "co")]
    pub collateral: Decimal,
    #[serde(rename = "borrowed", skip_serializing_if = "Option::is_none")]
    pub borrowed: Option<Decimal>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PerpsPositionLite {
    #[serde(rename = "i")]
    pub position_id: u64,
    #[serde(rename = "s")]
    pub symbol: String,
    #[serde(rename = "sz")]
    pub position_size: Decimal,
    #[serde(rename = "ep")]
    pub entry_price: Decimal,
    #[serde(rename = "iw", skip_serializing_if = "Option::is_none")]
    pub isolated_margin: Option<Decimal>,
    #[serde(rename = "ps")]
    pub position_side: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PerpsLiquidatedPosition {
    #[serde(rename = "s")]
    pub symbol: String,
    #[serde(rename = "ps")]
    pub position_side: String,
    #[serde(rename = "sz")]
    pub position_size: Decimal,
    #[serde(rename = "mp")]
    pub mark_price: Decimal,
    #[serde(rename = "lp", skip_serializing_if = "Option::is_none")]
    pub liquidation_price: Option<Decimal>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SpotOrderUpdate {
    #[serde(flatten)]
    pub spot_order: SpotOrder,
    #[serde(rename = "T")]
    pub updated_at: u64,
    #[serde(rename = "t", skip_serializing_if = "Option::is_none")]
    pub trade_id: Option<u64>,
    #[serde(rename = "l", skip_serializing_if = "Option::is_none")]
    pub last_qty: Option<Decimal>,
    #[serde(rename = "L", skip_serializing_if = "Option::is_none")]
    pub last_px: Option<Decimal>,
    #[serde(rename = "n", skip_serializing_if = "Option::is_none")]
    pub fee: Option<Decimal>,
    #[serde(rename = "m", skip_serializing_if = "Option::is_none")]
    pub is_maker: Option<bool>,
    #[serde(rename = "x", skip_serializing_if = "Option::is_none")]
    pub exec_type: Option<String>,
    #[serde(rename = "r", skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WsSpotOrderUpdate {
    #[serde(rename = "E")]
    pub event_time: u64,
    #[serde(flatten)]
    pub spot_order_update: SpotOrderUpdate,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PerpsOrderUpdate {
    #[serde(flatten)]
    pub perps_order: PerpsOrder,
    #[serde(rename = "T")]
    pub updated_at: u64,
    #[serde(rename = "t", skip_serializing_if = "Option::is_none")]
    pub trade_id: Option<u64>,
    #[serde(rename = "l", skip_serializing_if = "Option::is_none")]
    pub last_qty: Option<Decimal>,
    #[serde(rename = "L", skip_serializing_if = "Option::is_none")]
    pub last_px: Option<Decimal>,
    #[serde(rename = "n", skip_serializing_if = "Option::is_none")]
    pub fee: Option<Decimal>,
    #[serde(rename = "m", skip_serializing_if = "Option::is_none")]
    pub is_maker: Option<bool>,
    #[serde(rename = "x", skip_serializing_if = "Option::is_none")]
    pub exec_type: Option<String>,
    #[serde(rename = "r", skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WsPerpsOrderUpdate {
    #[serde(rename = "E")]
    pub event_time: u64,
    #[serde(flatten)]
    pub perps_order_update: PerpsOrderUpdate,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WsUserLiquidation {
    #[serde(rename = "E")]
    pub event_time: Option<u64>,
    #[serde(rename = "type")]
    pub r#type: String,
    #[serde(rename = "lid")]
    pub liquidator: u64,
    #[serde(rename = "aid")]
    pub account_id: u64,
    #[serde(rename = "av")]
    pub account_value: Decimal,
    #[serde(rename = "mm")]
    pub margin_mode: String,
    #[serde(
        rename = "B",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null"
    )]
    pub balances: Vec<PerpsBalanceLite>,
    #[serde(
        rename = "P",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null"
    )]
    pub positions: Vec<PerpsLiquidatedPosition>,
}
