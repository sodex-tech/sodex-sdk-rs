use super::fund::ShareToken;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DcaHistory {
    pub fund_id: String,
    pub range: String,
    pub return_rate: String,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub points: Vec<DcaPoint>,
    pub ready: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DcaPoint {
    pub trade_date: String,
    pub return_rate: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecurringBuys {
    pub address: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub available_assets: Option<String>,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub plans: Vec<RecurringPlan>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecurringPlan {
    pub chain_id: String,
    pub dca_address: String,
    pub plan_index: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fund_id: Option<String>,
    pub target: String,
    pub amount: String,
    pub plan_type: String,
    pub day_of_period: i64,
    pub created_at: String,
    pub status: String,
    pub successful_execution_count: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_scheduled_at: Option<String>,
    pub share: ShareToken,
    pub total_buy_amount: String,
    pub total_buy_shares: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avg_cost: Option<String>,
    pub processing_amount: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub processing_amount_estimated: Option<String>,
    pub statistics_complete: bool,
    pub totals_allocated: bool,
    pub anomaly_count: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecurringBuyExecutions {
    pub address: String,
    pub chain_id: String,
    pub dca_address: String,
    pub plan_index: String,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub executions: Vec<RecurringBuyExecution>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecurringBuyExecution {
    pub scheduled_local_date: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheduled_at: Option<String>,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub amount: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attempted_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub executed_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tx_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vault_request_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub final_shares_raw: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination: Option<i64>,
}
