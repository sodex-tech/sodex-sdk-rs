use super::deposit::DepositAMLResult;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DepositWithdrawalRecord {
    pub account: String,
    pub amount: String,
    pub chain: String,
    pub coin: String,
    pub decimals: u8,
    pub fail_code: String,
    pub fail_reason: String,
    pub n: String,
    pub receiver: String,
    pub report_amount: String,
    pub sender: String,
    pub status: String,
    pub status_time: i64,
    #[serde(rename = "stmp")]
    pub timestamp: i64,
    pub token: String,
    pub tx_hash: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin_tx_hash: Option<String>,
    pub r#type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub withdraw_fee: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub withdraw_id: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DepositWithdrawalHistory {
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub records: Vec<DepositWithdrawalRecord>,
    pub total: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferStatus {
    #[serde(flatten)]
    pub deposit_withdrawal_history: DepositWithdrawalHistory,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aml: Option<DepositAMLResult>,
}
