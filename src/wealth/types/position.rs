use super::fund::{ShareToken, SpotMarket};
use super::subscription::BridgeAvailability;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PositionAsset {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    pub decimals: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Positions {
    pub address: String,
    pub as_of_block: u64,
    pub summary: PositionSummary,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub positions: Vec<Position>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub predeposit: Option<PositionPredeposit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bridge_status: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PositionSummary {
    pub processing_cost: String,
    pub pending_proceeds: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub predeposit_assets: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub incomplete: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PositionPredeposit {
    pub status: String,
    pub as_of_block: u64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Position {
    pub fund_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vault_address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share: Option<ShareToken>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spot: Option<SpotMarket>,
    pub pending_redeem_shares: String,
    pub pending_deposit_shares: String,
    pub processing_cost: String,
    pub pending_proceeds: String,
    pub cost_basis: String,
    pub ledger_shares: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evm_shares: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spot_shares: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub perp_shares: Option<String>,
    pub subscribe_shares: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avg_cost: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avg_cost_with_airdrop: Option<String>,
    pub completed_cost: String,
    pub redeemed_shares: String,
    pub asset: PositionAsset,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bridge: Option<BridgeAvailability>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pnl {
    pub address: String,
    pub currency: String,
    pub settled_value: String,
    pub total_cost: String,
    pub total_pnl: String,
    pub total_realized_pnl: String,
    pub total_unrealized_pnl: String,
    pub total_pnl24h: String,
    pub in_flight_value: String,
    pub total_value: String,
    pub total_wealth: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unpriced_funds: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub complete: Option<bool>,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub incomplete_funds: Vec<String>,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub incomplete24h_funds: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bridge_status: Option<String>,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub positions: Vec<PnlPosition>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PnlPosition {
    pub fund_id: String,
    pub source: String,
    pub shares: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avg_cost_with_airdrop: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_as_of: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub market_value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unrealized_pnl: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub realized_pnl: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pnl24h: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price24h_ago: Option<String>,
    pub priced: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bridge: Option<BridgeAvailability>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PnlHistory {
    pub address: String,
    pub currency: String,
    pub interval: String,
    pub range: String,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub points: Vec<PnlHistoryPoint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bridge_status: Option<String>,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub incomplete_funds: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accounting_from: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PnlHistoryPoint {
    pub ts: String,
    pub pnl: String,
    pub settled_value: String,
    pub in_flight_value: String,
    pub total_value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub incomplete: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tvl {
    pub address: String,
    pub currency: String,
    pub settled_value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot_at: Option<String>,
    pub incomplete: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bridge_settled_value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unpriced_funds: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TvlTwa {
    pub address: String,
    pub currency: String,
    pub from_ms: i64,
    pub to_ms: i64,
    pub twa_value: String,
    pub samples: i64,
    pub incomplete: bool,
}
