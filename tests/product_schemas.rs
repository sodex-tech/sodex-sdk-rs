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

fn wealth_ssi_fixtures() -> Value {
    // Verbatim payloads from the Go gateway's TestWealthSSIV2PayloadsPreserveFields.
    serde_json::from_str(include_str!("fixtures/wealth-ssi-v2.json")).unwrap()
}

#[test]
fn wealth_ssi_v2_gateway_fixtures_preserve_signed_quotes_and_rejections() {
    use sodex_sdk::wealth::types::RfqQuote;

    let fixtures = wealth_ssi_fixtures();
    for (fixture, quotable) in [("rfqQuoteOKResp", true), ("rfqQuoteRej", false)] {
        let payload = fixtures[fixture]["data"].clone();
        let quote: RfqQuote = read(payload.clone());
        assert_eq!(quote.quotable, quotable);
        assert_eq!(quote.protocol.as_deref(), Some("ssi-v2-rfq"));
        assert_eq!(quote.request_id.as_deref(), payload["requestId"].as_str());
        if let Some(ssi) = &quote.ssi {
            assert_eq!(ssi.order.nonce, "3436");
            assert_eq!(ssi.order.taker_amounts, ["10000000000000000000"]);
            assert_eq!(ssi.pricing.as_ref().unwrap().spread_bps, 0);
        } else {
            let reason = quote.reason.as_ref().unwrap();
            assert!(reason.detail.is_empty());
            assert_eq!(
                reason.message.as_deref(),
                Some("orderbook depth insufficient")
            );
        }
        assert_eq!(serde_json::to_value(quote).unwrap(), payload);
    }
}

#[test]
fn wealth_ssi_signed_order_rejects_null_maker_tokens() {
    use sodex_sdk::wealth::types::SsiRfqOrder;

    let mut order = wealth_ssi_fixtures()["rfqQuoteOKResp"]["data"]["ssi"]["order"].clone();
    assert!(serde_json::from_value::<SsiRfqOrder>(order.clone()).is_ok());
    order["makerTokens"] = Value::Null;
    let error = serde_json::from_value::<SsiRfqOrder>(order).unwrap_err();
    assert!(error.to_string().contains("invalid type: null"), "{error}");
}

#[test]
fn wealth_ssi_v2_fund_and_history_models_preserve_gateway_fields() {
    use sodex_sdk::wealth::types::{FundDetail, FundDetails, FundSummary};

    let fixtures = wealth_ssi_fixtures();
    let payload = fixtures["fundDetailResp"]["data"].clone();
    let detail: FundDetail = read(payload.clone());
    let summary: FundSummary = read(payload.clone());
    assert_eq!(summary.trading_channel.as_deref(), Some("ssi-v2-rfq"));
    assert_eq!(summary.supports_recurring_buy, Some(false));
    assert_eq!(detail.contracts.ssi_chain_id, Some(286623));
    assert_eq!(serde_json::to_value(detail).unwrap(), payload);

    let history: FundDetails = read(fixtures["fundDetailsRsp"]["data"].clone());
    assert_eq!(
        history.entries[0].ssi_resolution_tx_hash.as_deref(),
        Some("0xsettle")
    );
    assert_eq!(
        serde_json::to_value(&history.entries[0]).unwrap(),
        fixtures["fundDetailsRsp"]["data"]["entries"][0]
    );
}

#[test]
fn wealth_market_dca_returns_preserve_decimal_strings_and_omit_unavailable_rates() {
    use sodex_sdk::wealth::types::MarketQuote;

    for (row, expected) in [
        (
            json!({"fundId":"CXMT", "price":"4", "dcaReturnRate1Y":"0", "dcaReturnRate3Y":"0.15200"}),
            [Some("0"), Some("0.15200")],
        ),
        (
            json!({"fundId":"CXMT", "price":"4", "dcaReturnRate1Y":null}),
            [None, None],
        ),
        (
            json!({"fundId":"CXMT", "price":"4", "dcaReturnRate3Y":null}),
            [None, None],
        ),
    ] {
        let quote: MarketQuote = read(row);
        assert_eq!(
            [
                quote.dca_return_rate_1y.as_deref(),
                quote.dca_return_rate_3y.as_deref()
            ],
            expected
        );
        let encoded = serde_json::to_value(quote).unwrap();
        for (key, rate) in ["dcaReturnRate1Y", "dcaReturnRate3Y"]
            .into_iter()
            .zip(expected)
        {
            assert_eq!(encoded.get(key).map(|value| value.as_str().unwrap()), rate);
        }
    }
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
