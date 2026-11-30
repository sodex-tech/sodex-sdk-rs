use crate::Decimal;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LotteryMetadata {
    pub contracts: LotteryContracts,
    pub reward_token: Option<RewardToken>,
    #[serde(default)]
    pub reward_tokens: Vec<RewardToken>,
    pub rules: LotteryRules,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LotteryContracts {
    pub treasure_box: String,
    pub distribute: String,
    pub pfp: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RewardToken {
    pub asset: RewardAsset,
    pub price_usd: Decimal,
    pub video_url: String,
    pub destination: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RewardAsset {
    pub address: String,
    pub symbol: String,
    pub decimals: u8,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LotteryRules {
    pub volume_per_box_u: u64,
    pub taker_weight_bps: u64,
    pub maker_weight_bps: u64,
    pub newcomer_max_u_at_bound: u64,
    pub max_trade_boxes_per_wallet: Option<u64>,
    pub milestones: Vec<LotteryMilestone>,
    pub reward_bands: Vec<RewardBand>,
    pub merge_size: BTreeMap<String, u64>,
    pub trade_box_levels: Vec<String>,
    pub limits: LotteryLimits,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LotteryMilestone {
    pub threshold_u: u64,
    pub beneficiary: String,
    pub level: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RewardBand {
    pub level: String,
    pub min_usd: Decimal,
    pub max_usd: Decimal,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LotteryLimits {
    pub max_treasure_open: u64,
    pub max_box_open: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LotteryFeed {
    pub min_level: String,
    pub items: Vec<LotteryFeedItem>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LotteryFeedItem {
    pub kind: String,
    pub ts_ms: u64,
    pub wallet: String,
    pub level: String,
    pub token_id: u64,
    pub reward_usd: Decimal,
    pub reward: LotteryReward,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pfp: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LotteryReward {
    pub asset: RewardAsset,
    pub amount: Decimal,
    pub amount_raw: String,
}

/// Claimable treasure counts for the authenticated wallet.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Treasures {
    pub total: u64,
    pub by_source: BTreeMap<String, u64>,
    pub max_per_open: u64,
    pub lifetime: TreasureLifetime,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TreasureLifetime {
    pub granted: u64,
    pub opened: u64,
    pub by_source: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoxInventory {
    pub total: u64,
    pub max_per_open: u64,
    pub by_level: Vec<BoxLevelCount>,
    pub boxes: Vec<OwnedBox>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoxLevelCount {
    pub level: String,
    pub count: u64,
    pub merge_size: u64,
    pub can_merge_now: bool,
    pub merges_available: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnedBox {
    pub token_id: u64,
    pub level: String,
    pub source: String,
    pub minted_at: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoxSignParams {
    pub chain_id: String,
    pub verifying_contract: crate::Address,
    pub domain_name: String,
    pub domain_version: String,
    pub primary_type: String,
    pub nonce: String,
    pub deadline: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LotteryJob {
    pub job_id: u64,
    pub kind: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minted: Option<Vec<MintedBox>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boxes: Option<Vec<RevealedBox>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<MergedBox>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MintedBox {
    pub token_id: u64,
    pub level: String,
    pub source: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RevealedBox {
    pub token_id: u64,
    pub reward_usd: Decimal,
    pub reward: LotteryReward,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pfp_token_id: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergedBox {
    pub token_id: u64,
    pub level: String,
    pub consumed_token_ids: Vec<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct LotteryJobs {
    pub jobs: Vec<LotteryJob>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawEntries {
    pub round: u64,
    pub status: String,
    pub deadline_ms: u64,
    pub tickets: u64,
    pub boxes: u64,
    pub by_level: Vec<DrawLevel>,
    pub total: u64,
    pub entries: Vec<DrawEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wins: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawLevel {
    pub level: String,
    /// The public schema does not define a fixed set of per-level statistics.
    #[serde(flatten)]
    pub counts: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawEntry {
    pub token_id: u64,
    pub level: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub won: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prize_level: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct LotteryLedger {
    pub total: u64,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub filter_type: Option<String>,
    pub items: Vec<LedgerItem>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerItem {
    pub kind: String,
    pub ts_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<crate::Address>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<crate::Address>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reward_usd: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reward: Option<LotteryReward>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LotteryHistory {
    pub total: u64,
    pub total_reward_usd: Decimal,
    pub total_reward_by_asset: Vec<LotteryReward>,
    pub items: Vec<SettledOpening>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettledOpening {
    pub request_id: u64,
    pub token_id: u64,
    pub level: String,
    pub reward_usd: Decimal,
    pub reward: LotteryReward,
    pub settled_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pfp_token_id: Option<u64>,
}
