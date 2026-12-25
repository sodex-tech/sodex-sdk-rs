use serde::{Deserialize, Serialize};

/// Unsigned fields of a mainnet Mirror refund. Preserve the exact casing sent to Gateway.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DepositRefund {
    pub account: String,
    pub chain: String,
    pub token: String,
    pub tx_hash: String,
    pub event_index: String,
    pub refund_address: String,
    /// 16 random bytes as 32 lowercase hex digits without a prefix.
    pub nonce: String,
    /// Canonical decimal Unix seconds. Set this within Mirror's 300-second expiry window.
    pub expiry_time: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignedDepositRefund {
    #[serde(flatten)]
    pub refund: DepositRefund,
    /// 0x-prefixed, 65-byte EIP-191 signature.
    pub account_sign: String,
}

/// Gateway returns an empty object on acceptance. Read deposit status for completion.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DepositRefundResponse {}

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
