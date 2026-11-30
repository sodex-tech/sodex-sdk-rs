use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PfpInventory {
    pub total: u64,
    pub pfps: Vec<HeldPfp>,
    pub won: Vec<WonPfp>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HeldPfp {
    pub profile_token_id: u64,
    pub source: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WonPfp {
    pub profile_token_id: u64,
    pub from_box_token_id: u64,
    pub request_id: u64,
    pub held: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CybereatorConfig {
    pub chain_id: u64,
    pub rpc: String,
    pub contracts: CybereatorContracts,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CybereatorContracts {
    #[serde(rename = "Cybereator")]
    pub cybereator: crate::Address,
    #[serde(rename = "CybereatorOpener")]
    pub opener: crate::Address,
    #[serde(rename = "SoDEXTreasureBox")]
    pub treasure_box: crate::Address,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CybereatorProfile {
    pub id: u64,
    pub stage: String,
    pub open_block: Option<u64>,
    pub open_index: Option<u64>,
    pub metadata: Option<ProfileMetadata>,
    pub rarity: Option<serde_json::Map<String, serde_json::Value>>,
    pub image: Option<String>,
    pub thumb: Option<String>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ProfileMetadata {
    #[serde(default)]
    pub attributes: Vec<ProfileTrait>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ProfileTrait {
    pub trait_type: String,
    pub value: String,
}
