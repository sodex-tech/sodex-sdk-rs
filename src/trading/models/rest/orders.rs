use crate::Decimal;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Builder {
    #[serde(rename = "builderID")]
    pub builder_id: u64,
    pub fee_rate: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotOrder {
    pub symbol: String,
    #[serde(rename = "orderID")]
    pub order_id: u64,
    #[serde(rename = "clOrdID")]
    pub client_order_id: String,
    pub side: String,
    pub r#type: String,
    pub time_in_force: String,
    #[serde(
        default,
        deserialize_with = "crate::serde_helpers::opt_decimal_or_empty",
        skip_serializing_if = "Option::is_none"
    )]
    pub price: Option<Decimal>,
    #[serde(
        rename = "origQty",
        default,
        deserialize_with = "crate::serde_helpers::opt_decimal_or_empty",
        skip_serializing_if = "Option::is_none"
    )]
    pub quantity: Option<Decimal>,
    #[serde(
        default,
        deserialize_with = "crate::serde_helpers::opt_decimal_or_empty",
        skip_serializing_if = "Option::is_none"
    )]
    pub funds: Option<Decimal>,
    pub status: String,
    pub executed_qty: Decimal,
    pub executed_value: Decimal,
    pub margin_frozen: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub builder: Option<Builder>,
    pub created_at: u64,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotAccountOpenOrders {
    pub block_time: u64,
    pub block_height: u64,
    #[serde(deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub orders: Vec<SpotOrder>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerpsOrder {
    #[serde(flatten)]
    pub spot_order: SpotOrder,
    pub position_side: String,
    pub reduce_only: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_price: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger_type: Option<String>,
    #[serde(rename = "positionID", skip_serializing_if = "Option::is_none")]
    pub position_id: Option<u64>,
    #[serde(rename = "primaryOrderID", skip_serializing_if = "Option::is_none")]
    pub primary_order_id: Option<u64>,
    #[serde(
        rename = "attachedOrderIDs",
        alias = "attachedOrderIds",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub attached_order_ids: Vec<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerpsAccountOpenOrders {
    pub block_time: u64,
    pub block_height: u64,
    #[serde(deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub orders: Vec<PerpsOrder>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountTrade {
    pub symbol: String,
    #[serde(rename = "tradeID")]
    pub trade_id: u64,
    #[serde(rename = "orderID")]
    pub order_id: u64,
    #[serde(rename = "clOrdID")]
    pub client_order_id: String,
    pub side: String,
    pub price: Decimal,
    pub quantity: Decimal,
    pub fee: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub builder_fee: Option<Decimal>,
    pub fee_coin: String,
    #[serde(rename = "time")]
    pub timestamp: u64,
    pub is_maker: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountTwapOrder {
    pub symbol: String,
    #[serde(rename = "orderID")]
    pub order_id: u64,
    pub quantity: Decimal,
    pub side: String,
    pub minutes: u64,
    pub randomize: bool,
    pub reduce_only: bool,
    pub executed_qty: Decimal,
    pub executed_value: Decimal,
    pub created_at: u64,
    pub next_active_at: u64,
    pub active: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountTwapOrders {
    pub block_time: u64,
    pub block_height: u64,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub twaps: Vec<AccountTwapOrder>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountDcaOrder {
    pub symbol: String,
    #[serde(rename = "orderID")]
    pub order_id: u64,
    pub amount: Decimal,
    pub side: String,
    pub schedule: DcaSchedule,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_price: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_price: Option<Decimal>,
    pub randomize: bool,
    pub immediate: bool,
    pub executed_qty: Decimal,
    pub executed_value: Decimal,
    pub failures: u32,
    pub created_at: u64,
    pub next_active_at: u64,
    pub status: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountDcaOrders {
    pub block_time: u64,
    pub block_height: u64,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub dcas: Vec<AccountDcaOrder>,
}

/// UTC schedule returned for a recurring order. The gateway may add schedule kinds.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DcaSchedule {
    pub kind: String,
    pub hour: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day: Option<u32>,
}
