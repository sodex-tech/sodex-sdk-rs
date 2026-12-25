use super::fund::{ShareToken, SpotMarket};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FundSubscription {
    pub subscribe_deadline: i64,
    pub unsubscribe_deadline: i64,
    pub total_subscribed: String,
    pub minimum_subscribe_amount: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeAvailability {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_chain_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub as_of_block: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub balance_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accounting_basis: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accounting_from: Option<String>,
    #[serde(
        rename = "venueReconciliation",
        skip_serializing_if = "Option::is_none"
    )]
    pub venue_reconciliation: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_as_of: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub market_value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub realized_pnl: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unrealized_pnl: Option<String>,
    #[serde(
        rename = "pendingUnrealizedPnl",
        skip_serializing_if = "Option::is_none"
    )]
    pub pending_unrealized_pnl: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_pnl: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub in_flight_value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pnl24h: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price24h_ago: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FundDetails {
    pub address: String,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub totals: Vec<FundDetailTotals>,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub entries: Vec<FundDetailEntry>,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub unavailable_totals_fund_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bridge_status: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FundDetailTotals {
    pub fund_id: String,
    pub shares: String,
    pub subscribe_shares: String,
    pub pending_redeem_shares: String,
    pub pending_deposit_shares: String,
    pub processing_cost: String,
    pub pending_proceeds: String,
    pub completed_cost: String,
    pub cost_basis: String,
    pub redeemed_shares: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avg_cost: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avg_cost_with_airdrop: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share: Option<ShareToken>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spot: Option<SpotMarket>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FundDetailEntry {
    pub fund_id: String,
    pub kind: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transaction_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_estimated: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shares: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requested_shares: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proceeds: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancellable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancellable_until: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claimable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delayed_pending: Option<bool>,
    pub at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requested_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priced_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tx_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancel_tx_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssi_resolution_tx_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cl_ord_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_index: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheduled_local_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bridge: Option<FundDetailBridge>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transfer: Option<FundDetailTransfer>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FundDetailBridge {
    pub source_chain_id: String,
    pub contract: String,
    pub order_id: String,
    pub stage: String,
    pub data_quality: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination_tx: Option<String>,
    pub to_clob: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FundDetailTransfer {
    pub from: String,
    pub to: String,
    pub token: String,
    pub block_number: u64,
    pub log_index: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InFlight {
    pub address: String,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub funds: Vec<InFlightFund>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bridge_status: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InFlightFund {
    pub fund_id: String,
    pub nav: String,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub in_flight: Vec<InFlightBucket>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bridge: Option<InFlightBridge>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InFlightBridge {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_status: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InFlightBucket {
    pub kind: String,
    pub stage: String,
    pub direction: String,
    pub unit: String,
    pub amount: String,
    pub count: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RfqQuoteRequest {
    pub side: String,
    pub owner: String,
    pub pay_amount: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RfqQuote {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    pub quotable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<RfqRejection>,
    pub fund_id: String,
    pub vault: String,
    pub side: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pay_amount: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receive_amount: Option<String>,
    pub nonce: u64,
    pub deadline: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usd_price: Option<String>,
    pub expires_in_ms: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssi: Option<SsiRfqQuote>,
}

/// Signed payload for an SSI-v2 RFQ quote.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SsiRfqQuote {
    pub quote_id: String,
    pub digest: String,
    pub order: SsiRfqOrder,
    pub signature: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pricing: Option<SsiRfqPricing>,
    pub minimum_receive_amount: String,
    pub expected_receive_amount: String,
}

/// SSI-v2 order as returned by the gateway, preserving raw numeric strings.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SsiRfqOrder {
    pub requester: String,
    pub maker: String,
    pub taker: String,
    pub beneficiary: String,
    pub expiry: String,
    pub nonce: String,
    pub maker_rate: String,
    pub taker_rate: String,
    // These EIP-712 signed arrays must be present. Defaulting null would change the signed order.
    pub maker_tokens: Vec<String>,
    pub maker_amounts: Vec<String>,
    pub taker_tokens: Vec<String>,
    pub taker_amounts: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SsiRfqPricing {
    pub raw_notional_wad: String,
    pub spread_bps: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RfqRejection {
    pub code: String,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maker_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggested_field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggested_amount: Option<String>,
}
