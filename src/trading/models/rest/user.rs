use crate::Decimal;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EVMBalance {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    pub coin: String,
    pub total: Decimal,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EVMAccountBalances {
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub balances: Vec<EVMBalance>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserSubaccounts {
    #[serde(rename = "userID")]
    pub user_id: u64,
    #[serde(rename = "primaryAccountID")]
    pub primary_account_id: u64,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub subaccounts: Vec<Subaccount>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Subaccount {
    pub id: u64,
    pub evm_address: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountApiKey {
    pub name: String,
    pub r#type: String,
    pub public_key: String,
    pub expires_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permissions: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountApiKeys {
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub spot: Vec<AccountApiKey>,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub perps: Vec<AccountApiKey>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountBuilder {
    #[serde(rename = "userID")]
    pub user_id: u64,
    #[serde(rename = "builderID")]
    pub builder_id: u64,
    pub fee_rate: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Builders {
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub spot: Vec<AccountBuilder>,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub perps: Vec<AccountBuilder>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AnnouncementArticle {
    #[serde(rename = "id")]
    pub id: i64,
    #[serde(rename = "externalId")]
    pub external_id: String,
    #[serde(rename = "style")]
    pub style: String,
    #[serde(rename = "title")]
    pub title: String,
    #[serde(
        rename = "label_names",
        deserialize_with = "crate::serde_helpers::vec_or_null"
    )]
    pub label_names: Vec<String>,
    #[serde(rename = "startTime")]
    pub start_time: i64,
    #[serde(rename = "endTime")]
    pub end_time: i64,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    #[serde(rename = "updatedAt")]
    pub updated_at: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AnnouncementList {
    #[serde(
        rename = "articles",
        deserialize_with = "crate::serde_helpers::vec_skip_null"
    )]
    pub articles: Vec<AnnouncementArticle>,
    #[serde(rename = "page")]
    pub page: i64,
    #[serde(rename = "size")]
    pub size: i64,
    #[serde(rename = "count")]
    pub count: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AnnouncementDetail {
    #[serde(flatten)]
    pub announcement_article: AnnouncementArticle,
    #[serde(rename = "body")]
    pub body: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BuilderFeeStats {
    #[serde(rename = "address", skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "builderCode")]
    pub builder_code: String,
    #[serde(rename = "userCount")]
    pub user_count: String,
    #[serde(rename = "builderFee")]
    pub builder_fee: Decimal,
    #[serde(rename = "tradeCount")]
    pub trade_count: String,
    #[serde(rename = "tradeVolume")]
    pub trade_volume: Decimal,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BuilderFeeDailyStats {
    #[serde(rename = "date")]
    pub date: String,
    #[serde(rename = "userCount")]
    pub user_count: String,
    #[serde(rename = "builderFee")]
    pub builder_fee: Decimal,
    #[serde(rename = "tradeCount")]
    pub trade_count: String,
    #[serde(rename = "tradeVolume")]
    pub trade_volume: Decimal,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct UserTransactionQuotaStats {
    #[serde(rename = "userID")]
    pub user_id: u64,
    #[serde(rename = "cumulativeTxNum")]
    pub cumulative_tx_num: u64,
    #[serde(rename = "cumulativeCancelNum")]
    pub cumulative_cancel_num: u64,
    #[serde(rename = "cumulativeVolume")]
    pub cumulative_volume: Decimal,
    #[serde(rename = "transactionQuota")]
    pub transaction_quota: i64,
    #[serde(rename = "transactionQuotaUsed")]
    pub transaction_quota_used: u64,
    #[serde(rename = "transactionQuotaRemaining")]
    pub transaction_quota_remaining: i64,
    #[serde(rename = "transactionQuotaOverridden")]
    pub transaction_quota_overridden: bool,
    #[serde(rename = "cancelQuota")]
    pub cancel_quota: i64,
    #[serde(rename = "cancelQuotaUsed")]
    pub cancel_quota_used: u64,
    #[serde(rename = "cancelQuotaRemaining")]
    pub cancel_quota_remaining: i64,
}
