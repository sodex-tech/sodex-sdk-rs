use crate::Decimal;

use serde::{Deserialize, Serialize};
use serde_json::Number;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PointsWeek {
    pub week_no: u64,
    pub week_name: String,
    pub week_status: String,
    pub week_pool_points: Number,
    pub next_week_start_time: Option<u64>,
    pub distribution_time: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct VolumeWeights {
    pub activity_id: u64,
    pub round: VolumeRound,
    pub weights: Vec<VolumeWeight>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct VolumeRound {
    pub round_id: u64,
    pub start_ts_ms: u64,
    pub end_ts_ms: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct VolumeWeight {
    pub market_type: String,
    pub symbol_id: u64,
    pub symbol: String,
    pub coefficient: Decimal,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PointsSummary {
    pub total_points: Number,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_points: Option<Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boost_points: Option<Number>,
    pub referral_points: Number,
    pub current_tier: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_tier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_tier_points: Option<Number>,
    pub rank: u64,
    pub total_user: u64,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PointsWeekPerformance {
    pub week_no: u64,
    pub week_name: String,
    pub week_start_time: u64,
    pub week_end_time: u64,
    pub spot_volume: Number,
    pub futures_volume: Number,
    pub rank: u64,
    pub points: Number,
    pub points_status: String,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}
