#![cfg(feature = "http")]

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sodex_sdk::{
    Address, B256, Decimal,
    relayer::{TransactionState, TransactionStatus},
    rewards::types::*,
};

fn read<T: DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value)
        .unwrap_or_else(|err| panic!("{}: {err}", std::any::type_name::<T>()))
}

#[test]
fn rewards_models_decode_authenticated_and_public_response_shapes() {
    let fixtures: Value =
        serde_json::from_str(include_str!("fixtures/rewards-schema.json")).unwrap();
    let get = |key: &str| fixtures[key].clone();
    assert_eq!(read::<Treasures>(get("treasures")).max_per_open, 100);
    let boxes = read::<BoxInventory>(get("boxes"));
    assert_eq!(boxes.max_per_open, 30);
    assert_eq!(boxes.by_level[2].level, "Rare");
    assert_eq!(boxes.by_level[2].merge_size, 4);
    let jobs = read::<LotteryJobs>(get("jobs"));
    assert_eq!(jobs.jobs[0].job_id, 17);
    assert_eq!(jobs.jobs[0].status, "pending");
    let draw = read::<DrawEntries>(get("draw"));
    assert_eq!(draw.round, 2);
    assert_eq!(draw.status, "distributed");
    assert_eq!(draw.wins, Some(0));
    let ledger = read::<LotteryLedger>(get("ledger"));
    assert_eq!(ledger.items[0].ts_ms, 1_700_000_000_123);
    assert_eq!(ledger.items[0].reward_usd, Some(Decimal::new(125, 2)));
    let history = read::<LotteryHistory>(get("history"));
    assert_eq!(history.total_reward_usd, Decimal::new(125, 2));
    assert_eq!(history.total_reward_by_asset[0].asset.symbol, "DEMO");
    assert_eq!(history.items[0].pfp_token_id, Some(42));
    let inventory = read::<PfpInventory>(get("pfps"));
    assert_eq!(inventory.pfps[0].profile_token_id, 42);
    assert_eq!(inventory.won[0].from_box_token_id, 73);

    let summary = read::<PointsSummary>(get("points"));
    assert_eq!(summary.current_tier, "IRON");
    assert_eq!(summary.next_tier.as_deref(), Some("BRONZE"));
    assert!(summary.base_points.is_none() && summary.boost_points.is_none());
    let weeks = read::<Vec<PointsWeekPerformance>>(get("weeks"));
    assert_eq!(weeks.len(), 2);
    assert_eq!(weeks[1].week_no, 2);
    assert_eq!(weeks[1].points_status, "CONFIRMED");

    let config = read::<CybereatorConfig>(get("config"));
    assert_eq!(config.chain_id, 286623);
    assert_eq!(config.contracts.opener, Address::repeat_byte(2));
    let profile = read::<CybereatorProfile>(get("profile"));
    assert_eq!(profile.id, 42);
    let metadata = profile.metadata.unwrap();
    assert_eq!(metadata.attributes[1].trait_type, "Background");
    assert_eq!(metadata.attributes[1].value, "Sample Background");
    assert_eq!(
        read::<BoxSignParams>(get("sign-open")).primary_type,
        "RequestOpen"
    );
    assert_eq!(
        read::<BoxSignParams>(get("sign-merge")).primary_type,
        "RequestMerge"
    );
}

#[test]
fn rewards_pending_revealed_and_failed_jobs_decode_without_fabricating_fields() {
    let pending: LotteryJob = read(json!({"jobId":2,"kind":"open","status":"pending"}));
    assert!(pending.boxes.is_none() && pending.error.is_none());
    let revealed: LotteryJob = read(
        json!({"jobId":2,"kind":"open","status":"revealed","requestId":4,"boxes":[
            {"tokenId":5,"rewardUsd":"1.25","reward":{"asset":{"address":"0x123","symbol":"DEMO","decimals":6},"amount":"1.25","amountRaw":"1250000"},"pfpTokenId":8}
        ]}),
    );
    assert_eq!(revealed.boxes.unwrap()[0].pfp_token_id, Some(8));
    let failed: LotteryJob =
        read(json!({"jobId":2,"kind":"open","status":"failed","error":"failed"}));
    assert_eq!(failed.error.as_deref(), Some("failed"));
    let merged: LotteryJob = read(
        json!({"jobId":3,"kind":"merge","status":"revealed","requestId":9,"result":{"tokenId":16,"level":"Rare","consumedTokenIds":[1,2]}}),
    );
    assert_eq!(merged.result.unwrap().consumed_token_ids, [1, 2]);
    let claim: LotteryJob = read(
        json!({"jobId":4,"kind":"treasure","status":"revealed","minted":[{"tokenId":7,"level":"Rare","source":"test"}]}),
    );
    assert_eq!(claim.minted.unwrap()[0].token_id, 7);
}

#[test]
fn relayer_status_codes_and_replacement_hash_forms_decode() {
    let hash = B256::repeat_byte(1);
    let next = B256::repeat_byte(2);
    for (code, name, state) in [
        (0, "Unknown TxStatus (0)", TransactionState::Unknown(0)),
        (1, "TxStatusPending", TransactionState::Pending),
        (2, "TxStatusReplaced", TransactionState::Replaced),
        (3, "TxStatusConfirmed", TransactionState::Confirmed),
        (
            4,
            "TxStatusConfirmedFailed",
            TransactionState::ConfirmedFailed,
        ),
        (5, "FutureStatus", TransactionState::Unknown(5)),
    ] {
        let result: TransactionStatus = read(json!({"hash":hash,"status":name,"status_code":code}));
        assert_eq!(result.hash, hash);
        assert_eq!(result.state(), state);
        assert_eq!(result.replaced_by_hash, None);
    }
    let decode = |replacement| {
        read::<TransactionStatus>(
            json!({"hash":hash,"status":"TxStatusReplaced","status_code":2,"replaced_by_hash":replacement}),
        )
    };
    assert_eq!(decode(json!(next)).replaced_by_hash, Some(next));
    assert_eq!(decode(json!("")).replaced_by_hash, None);
    assert!(serde_json::from_value::<TransactionStatus>(json!({"hash":hash,"status":"TxStatusReplaced","status_code":2,"replaced_by_hash":"invalid"})).is_err());
}

#[test]
fn wealth_asset_accepts_a_null_website_list() {
    let info: sodex_sdk::wealth::types::WealthAssetBaseInfo =
        read(json!({"fullName":"Example","intro":"","websiteInfoList":null}));
    assert!(info.website_info_list.is_empty());
}
