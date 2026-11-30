use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetConfig {
    pub asset_name: String,
    #[serde(rename = "valueChainMetadata")]
    pub value_chain: ValueChainMetadata,
    #[serde(rename = "sodexMetadata", skip_serializing_if = "Option::is_none")]
    pub so_dex: Option<SoDEXMetadata>,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub chains: Vec<ChainConfig>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValueChainMetadata {
    pub token_name: String,
    pub token_symbol: String,
    pub token_decimals: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evm_address: Option<String>,
    pub is_native_token: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrapped_token: Option<WrappedTokenMetadata>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WrappedTokenMetadata {
    pub token_name: String,
    pub token_symbol: String,
    pub token_decimals: u8,
    pub evm_address: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoDEXMetadata {
    pub id: u64,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_price: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin_ratio: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChainConfig {
    pub chain_name: String,
    pub is_native_token: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bridge: Option<BridgeMetadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custody: Option<CustodyMetadata>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeMetadata {
    pub bridge_address: String,
    pub min_deposit_amount: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_withdraw_amount: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub withdraw_fee: Option<String>,
    pub allow_deposit: bool,
    pub allow_withdraw: bool,
    #[serde(
        rename = "estimatedDepositSeconds",
        skip_serializing_if = "Option::is_none"
    )]
    pub estimated_deposit_seconds: Option<u64>,
    #[serde(
        rename = "estimatedWithdrawSeconds",
        skip_serializing_if = "Option::is_none"
    )]
    pub estimated_withdraw_seconds: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustodyMetadata {
    pub min_deposit_amount: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_withdraw_amount: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub withdraw_fee: Option<String>,
    pub allow_deposit: bool,
    pub allow_withdraw: bool,
    #[serde(
        rename = "estimatedDepositSeconds",
        skip_serializing_if = "Option::is_none"
    )]
    pub estimated_deposit_seconds: Option<u64>,
    #[serde(
        rename = "estimatedWithdrawSeconds",
        skip_serializing_if = "Option::is_none"
    )]
    pub estimated_withdraw_seconds: Option<u64>,
}
