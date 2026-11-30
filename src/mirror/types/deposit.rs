use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserDepositAddress {
    pub chain: String,
    pub address: String,
    pub status: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserDepositAddresses {
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub account_addresses: Vec<UserDepositAddress>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserStatus {
    pub status: String,
    #[serde(rename = "userID", skip_serializing_if = "Option::is_none")]
    pub user_id: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DepositAMLResult {
    #[serde(flatten)]
    pub bridge_deposit_aml_status: Option<BridgeDepositAMLStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeDepositOrder {
    pub chain: String,
    pub tx_hash: String,
    pub event_index: String,
    pub token: String,
    pub coin_symbol: String,
    pub sender: String,
    pub receiver: String,
    pub amount: String,
    pub decimals: u8,
    pub credit_to_spot: bool,
    pub aml_status: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeDepositAMLStatus {
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub orders: Vec<BridgeDepositOrder>,
    pub total: i64,
}
