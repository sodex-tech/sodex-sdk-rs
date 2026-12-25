use crate::Decimal;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotBalance {
    pub id: u64,
    pub coin: String,
    pub total: Decimal,
    pub locked: Decimal,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotAccountBalances {
    pub block_time: u64,
    pub block_height: u64,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub balances: Vec<SpotBalance>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerpsBalance {
    pub id: u64,
    pub coin: String,
    pub total: Decimal,
    pub collateral: Decimal,
    pub margin_ratio: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub borrowed: Option<Decimal>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerpsAccountBalances {
    pub block_time: u64,
    pub block_height: u64,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub balances: Vec<PerpsBalance>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerpsPosition {
    pub id: u64,
    pub symbol: String,
    pub margin_mode: String,
    pub position_side: String,
    pub size: Decimal,
    pub initial_margin: Decimal,
    pub avg_entry_price: Decimal,
    pub cum_open_cost: Decimal,
    pub cum_trading_fee: Decimal,
    pub cum_funding_fee: Decimal,
    pub cum_closed_size: Decimal,
    pub avg_close_price: Decimal,
    pub max_size: Decimal,
    #[serde(rename = "realizedPnL")]
    pub realized_pnl: Decimal,
    pub leverage: u32,
    pub active: bool,
    pub is_taken_over: bool,
    pub take_over_price: Decimal,
    pub created_at: u64,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerpsAccountPositions {
    pub block_time: u64,
    pub block_height: u64,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub positions: Vec<PerpsPosition>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerpsFunding {
    pub symbol: String,
    #[serde(rename = "positionID")]
    pub position_id: u64,
    pub position_side: String,
    pub funding_fee: Decimal,
    pub fee_coin: String,
    pub timestamp: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeeRate {
    pub maker_fee_rate: Decimal,
    pub taker_fee_rate: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fee_discount: Option<Decimal>,
    pub fee_tier: i64,
    pub staking_tier: i64,
    pub maker_rebate_tier: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerpsLiquidation {
    #[serde(rename = "accountID")]
    pub account_id: u64,
    pub liquidator: u64,
    pub account_value: Decimal,
    pub margin_mode: String,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub balances: Vec<PerpsLiquidationBalance>,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub positions: Vec<PerpsLiquidationPosition>,
    pub timestamp: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerpsLiquidationBalance {
    pub id: u64,
    pub coin: String,
    pub amount: Decimal,
    pub price: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin_ratio: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collateral_value: Option<Decimal>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerpsLiquidationPosition {
    pub symbol: String,
    pub side: String,
    pub size: Decimal,
    pub mark_price: Decimal,
    pub liquidation_price: Decimal,
    #[serde(rename = "unrealizedPnL", skip_serializing_if = "Option::is_none")]
    pub unrealized_pnl: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maintenance_margin: Option<Decimal>,
}
