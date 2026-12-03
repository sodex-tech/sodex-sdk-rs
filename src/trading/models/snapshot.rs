//! Compact frontend account snapshot models served by Trading REST.

use crate::{Address, Decimal};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotAccountState {
    pub user: Address,
    #[serde(rename = "aid")]
    pub account_id: u64,
    #[serde(rename = "uid")]
    pub user_id: u64,
    #[serde(
        rename = "B",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null"
    )]
    pub balances: Vec<SpotBalance>,
    #[serde(
        rename = "O",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null"
    )]
    pub orders: Vec<SpotOrder>,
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
#[serde(rename_all = "camelCase")]
pub struct PerpsAccountState {
    pub user: Address,
    #[serde(rename = "aid")]
    pub account_id: u64,
    #[serde(rename = "uid")]
    pub user_id: u64,
    #[serde(rename = "av")]
    pub account_value: Decimal,
    #[serde(rename = "mm")]
    pub maintenance_margin: Decimal,
    #[serde(rename = "mmr")]
    pub maintenance_margin_ratio: Decimal,
    #[serde(rename = "am")]
    pub available_margin: Decimal,
    #[serde(rename = "ami")]
    pub available_margin_isolated: Decimal,
    #[serde(rename = "amw")]
    pub available_margin_withdrawal: Decimal,
    #[serde(rename = "im")]
    pub isolated_margin: Decimal,
    #[serde(rename = "cm")]
    pub cross_margin: Decimal,
    #[serde(rename = "oim")]
    pub open_order_isolated_margin: Decimal,
    #[serde(rename = "ocm")]
    pub open_order_cross_margin: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credit: Option<CreditAccountInfo>,
    #[serde(
        rename = "B",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null"
    )]
    pub balances: Vec<PerpsBalanceDetailed>,
    #[serde(
        rename = "P",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null"
    )]
    pub positions: Vec<PerpsPosition>,
    #[serde(
        rename = "O",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null"
    )]
    pub orders: Vec<PerpsOrder>,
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
    #[serde(
        rename = "S",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null"
    )]
    pub symbol_configs: Vec<PerpsSymbolConfig>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotBalance {
    #[serde(rename = "i")]
    pub coin_id: u64,
    #[serde(rename = "a")]
    pub coin_name: String,
    #[serde(rename = "t")]
    pub total: Decimal,
    #[serde(rename = "l")]
    pub locked: Decimal,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerpsBalance {
    #[serde(rename = "i")]
    pub coin_id: u64,
    #[serde(rename = "a")]
    pub coin_name: String,
    #[serde(rename = "wb")]
    pub wallet_balance: Decimal,
    #[serde(rename = "co")]
    pub collateral: Decimal,
    #[serde(rename = "mr")]
    pub margin_ratio: Decimal,
    #[serde(rename = "px")]
    pub price: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub borrowed: Option<Decimal>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerpsBalanceDetailed {
    #[serde(flatten)]
    pub perps_balance: PerpsBalance,
    #[serde(rename = "iw")]
    pub isolated_margin: Decimal,
    #[serde(rename = "aw")]
    pub available_balance: Decimal,
    #[serde(rename = "at")]
    pub available_transfer: Decimal,
    #[serde(rename = "wm")]
    pub wallet_margin: Decimal,
    #[serde(rename = "am")]
    pub available_margin: Decimal,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerpsPosition {
    #[serde(rename = "i")]
    pub position_id: u64,
    #[serde(rename = "s")]
    pub symbol: String,
    #[serde(rename = "m")]
    pub margin_mode: String,
    #[serde(rename = "ps")]
    pub position_side: String,
    #[serde(rename = "sz")]
    pub position_size: Decimal,
    #[serde(rename = "ep")]
    pub entry_price: Decimal,
    #[serde(rename = "iw", skip_serializing_if = "Option::is_none")]
    pub isolated_margin: Option<Decimal>,
    #[serde(rename = "co")]
    pub cum_open_cost: Decimal,
    #[serde(rename = "cf")]
    pub cum_trading_fee: Decimal,
    #[serde(rename = "ff")]
    pub cum_funding_fee: Decimal,
    #[serde(rename = "cc")]
    pub cum_closed_size: Decimal,
    #[serde(rename = "cp")]
    pub close_price: Decimal,
    #[serde(rename = "ms")]
    pub max_size: Decimal,
    #[serde(rename = "cr")]
    pub realized_pnl: Decimal,
    #[serde(rename = "ur")]
    pub unrealized_pnl: Decimal,
    #[serde(rename = "l")]
    pub leverage: u32,
    #[serde(rename = "lp")]
    pub liquidation_price: Decimal,
    #[serde(rename = "ct", skip_serializing_if = "Option::is_none")]
    pub created_at: Option<u64>,
    #[serde(rename = "ut", skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerpsSymbolConfig {
    #[serde(rename = "s")]
    pub symbol: String,
    #[serde(rename = "l")]
    pub leverage: u32,
    #[serde(rename = "m")]
    pub margin_mode: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditMarginTable {
    pub safe_ratio: Decimal,
    pub reduce_only_ratio: Decimal,
    pub adl_ratio: Decimal,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditAccountInfo {
    pub oi_cap_abs: Decimal,
    pub oi_cap_rel: Decimal,
    #[serde(rename = "marginTableID")]
    pub margin_table_id: u64,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub allowlist: Vec<u64>,
    pub equity: Decimal,
    pub borrowed: Decimal,
    pub own_equity: Decimal,
    pub position_notional: Decimal,
    pub oi_capacity: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin_table: Option<CreditMarginTable>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotOrder {
    #[serde(rename = "s")]
    pub symbol: String,
    #[serde(rename = "c")]
    pub client_order_id: String,
    #[serde(rename = "i")]
    pub order_id: u64,
    #[serde(rename = "S")]
    pub side: String,
    #[serde(rename = "o")]
    pub r#type: String,
    #[serde(rename = "f")]
    pub time_in_force: String,
    #[serde(
        rename = "p",
        deserialize_with = "crate::serde_helpers::decimal_or_empty_as_zero"
    )]
    pub price: Decimal,
    #[serde(
        rename = "q",
        deserialize_with = "crate::serde_helpers::decimal_or_empty_as_zero"
    )]
    pub quantity: Decimal,
    #[serde(rename = "F", skip_serializing_if = "Option::is_none")]
    pub funds: Option<Decimal>,
    #[serde(rename = "X")]
    pub status: String,
    #[serde(rename = "z")]
    pub executed_qty: Decimal,
    #[serde(rename = "v")]
    pub executed_value: Decimal,
    #[serde(rename = "M")]
    pub margin_frozen: Decimal,
    #[serde(rename = "b", skip_serializing_if = "Option::is_none")]
    pub builder: Option<Builder>,
    #[serde(rename = "ct", skip_serializing_if = "Option::is_none")]
    pub created_at: Option<u64>,
    #[serde(rename = "ut", skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerpsOrder {
    #[serde(flatten)]
    pub spot_order: SpotOrder,
    #[serde(rename = "ps")]
    pub position_side: String,
    #[serde(rename = "R")]
    pub reduce_only: bool,
    #[serde(rename = "sp", skip_serializing_if = "Option::is_none")]
    pub stop_price: Option<Decimal>,
    #[serde(rename = "st", skip_serializing_if = "Option::is_none")]
    pub stop_type: Option<String>,
    #[serde(rename = "tt", skip_serializing_if = "Option::is_none")]
    pub trigger_type: Option<String>,
    #[serde(rename = "pid", skip_serializing_if = "Option::is_none")]
    pub position_id: Option<u64>,
    #[serde(rename = "poid", skip_serializing_if = "Option::is_none")]
    pub primary_order_id: Option<u64>,
    #[serde(
        rename = "aoids",
        default,
        deserialize_with = "crate::serde_helpers::vec_or_null",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub attached_order_ids: Vec<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DcaOrder {
    #[serde(rename = "s")]
    pub symbol: String,
    #[serde(rename = "i")]
    pub order_id: u64,
    #[serde(rename = "a")]
    pub amount: Decimal,
    #[serde(rename = "S")]
    pub side: String,
    #[serde(rename = "sc")]
    pub schedule: super::rest::orders::DcaSchedule,
    #[serde(rename = "lp", skip_serializing_if = "Option::is_none")]
    pub min_price: Option<Decimal>,
    #[serde(rename = "hp", skip_serializing_if = "Option::is_none")]
    pub max_price: Option<Decimal>,
    #[serde(rename = "r")]
    pub randomize: bool,
    #[serde(rename = "im")]
    pub immediate: bool,
    #[serde(rename = "z")]
    pub executed_qty: Decimal,
    #[serde(rename = "v")]
    pub executed_value: Decimal,
    #[serde(rename = "f")]
    pub failures: u32,
    #[serde(rename = "ct")]
    pub created_at: u64,
    #[serde(rename = "nt")]
    pub next_active_at: u64,
    #[serde(rename = "st")]
    pub status: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TwapOrder {
    #[serde(rename = "s")]
    pub symbol: String,
    #[serde(rename = "i")]
    pub order_id: u64,
    #[serde(rename = "S")]
    pub side: String,
    #[serde(rename = "q")]
    pub quantity: Decimal,
    #[serde(rename = "m")]
    pub minutes: u64,
    #[serde(rename = "r")]
    pub randomize: bool,
    #[serde(rename = "R")]
    pub reduce_only: bool,
    #[serde(rename = "z")]
    pub executed_qty: Decimal,
    #[serde(rename = "v")]
    pub executed_value: Decimal,
    #[serde(rename = "ct")]
    pub created_at: u64,
    #[serde(rename = "nt")]
    pub next_active_at: u64,
    #[serde(rename = "a")]
    pub active: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Builder {
    #[serde(rename = "i")]
    pub builder_id: u64,
    #[serde(rename = "f")]
    pub fee_rate: u64,
}
