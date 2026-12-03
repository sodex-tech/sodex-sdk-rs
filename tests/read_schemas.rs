#![cfg(feature = "http")]

use serde::de::DeserializeOwned;
use serde_json::Value;
use sodex_sdk::{
    mirror, rewards,
    trading::{
        account_types::{PerpsAccountState, SpotAccountState},
        read_types::{
            Candle, MarkPriceTicker, PerpsAccountBalances, PerpsTicker, SpotAccountBalances, Trade,
        },
        types::{PerpsSymbol, SpotSymbol, Symbol},
    },
    wealth,
};

#[test]
fn testnet_symbol_models_keep_every_wire_field() {
    for fixture in [
        include_str!("fixtures/testnet-spot-symbols.json"),
        include_str!("fixtures/testnet-perps-symbols.json"),
    ] {
        let envelope: Value = serde_json::from_str(fixture).unwrap();
        let symbol: Symbol = serde_json::from_value(envelope["data"][0].clone()).unwrap();
        assert_eq!(serde_json::to_value(&symbol).unwrap(), envelope["data"][0]);
    }
    let mut envelope: Value =
        serde_json::from_str(include_str!("fixtures/testnet-perps-symbols.json")).unwrap();
    let raw = &mut envelope["data"][0];
    raw["futureField"] = serde_json::from_str("1.2345678901234567890123456789").unwrap();
    raw["marginTiers"][0]["futureTierField"] = Value::Bool(true);
    let symbol: Symbol = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(symbol.max_leverage, Some(40));
    assert_eq!(symbol.margin_tiers.as_ref().unwrap().len(), 3);
    assert_eq!(serde_json::to_value(&symbol).unwrap(), *raw);
}

#[test]
fn gateway_read_models_decode_captured_responses() {
    let samples: Value =
        serde_json::from_str(include_str!("fixtures/read-responses.json")).unwrap();
    let decode = |key: &str| samples[key].clone();
    fn check<T: DeserializeOwned>(value: Value) -> T {
        serde_json::from_value(value)
            .unwrap_or_else(|error| panic!("{}: {error}", std::any::type_name::<T>()))
    }

    let mut tickers = decode("perps-ticker");
    let wire = "0.012345678901234567890123456789";
    tickers[0]["changePct"] = serde_json::from_str(wire).unwrap();
    let ticker = &check::<Vec<PerpsTicker>>(tickers)[0];
    assert_eq!(ticker.change_pct.as_ref().unwrap().to_string(), wire);
    assert!(ticker.mark_price > sodex_sdk::Decimal::ZERO);
    let spot = check::<SpotAccountState>(decode("spot-state"));
    assert_eq!(spot.account_id, 42);
    assert!(!spot.balances.is_empty());
    assert!(spot.orders.is_empty() && spot.dcas.is_empty());
    let perps = check::<PerpsAccountState>(decode("perps-state"));
    assert!(perps.positions.is_empty());
    check::<SpotAccountBalances>(decode("spot-balances"));
    check::<PerpsAccountBalances>(decode("perps-balances"));
    check::<Vec<wealth::types::FundSummary>>(decode("funds"));
    check::<Vec<Candle>>(decode("perps-candles"));
    check::<Vec<Trade>>(decode("perps-trades"));
    check::<Vec<MarkPriceTicker>>(decode("mark-price"));
    check::<wealth::types::FundDetail>(decode("wealth-detail"));
    check::<wealth::types::Markets>(decode("wealth-markets"));
    check::<Vec<mirror::types::AssetConfig>>(decode("mirror-assets"));
    check::<rewards::types::LotteryMetadata>(decode("reward-meta"));
    check::<rewards::types::LotteryFeed>(decode("reward-feed"));
    check::<rewards::types::PointsWeek>(decode("reward-week"));
    check::<rewards::types::VolumeWeights>(decode("reward-weights"));
}

#[test]
fn symbols_enforce_market_specific_required_fields() {
    let spot: Value =
        serde_json::from_str(include_str!("fixtures/testnet-spot-symbols.json")).unwrap();
    let perps: Value =
        serde_json::from_str(include_str!("fixtures/testnet-perps-symbols.json")).unwrap();
    let spot = &spot["data"][0];
    let perps = &perps["data"][0];
    assert_eq!(
        serde_json::to_value(serde_json::from_value::<SpotSymbol>(spot.clone()).unwrap()).unwrap(),
        *spot
    );
    assert_eq!(
        serde_json::to_value(serde_json::from_value::<PerpsSymbol>(perps.clone()).unwrap())
            .unwrap(),
        *perps
    );

    fn without(value: &Value, field: &str) -> Value {
        let mut value = value.clone();
        value.as_object_mut().unwrap().remove(field).unwrap();
        value
    }

    for field in ["baseCoinID", "quoteCoinID", "pricePrecision", "makerFee"] {
        assert!(
            serde_json::from_value::<SpotSymbol>(without(spot, field)).is_err(),
            "{field}"
        );
    }
    for field in ["baseCoin", "baseCoinPrecision", "quoteCoinPrecision"] {
        assert!(
            serde_json::from_value::<SpotSymbol>(without(spot, field)).is_ok(),
            "{field}"
        );
    }
    for field in [
        "baseCoin",
        "quoteCoin",
        "quoteCoinPrecision",
        "maxLeverage",
        "initLeverage",
        "marginTiers",
        "fundingInterval",
        "interestRate",
        "minFundingRate",
        "maxFundingRate",
    ] {
        assert!(
            serde_json::from_value::<PerpsSymbol>(without(perps, field)).is_err(),
            "{field}"
        );
    }
    for field in ["openInterestCap", "openInterestCapUSD"] {
        assert!(
            serde_json::from_value::<PerpsSymbol>(without(perps, field)).is_ok(),
            "{field}"
        );
    }
}

#[test]
fn perps_ticker_accepts_missing_changes_while_spot_requires_them() {
    use sodex_sdk::trading::read_types::SpotTicker;
    let fixture: Value =
        serde_json::from_str(include_str!("fixtures/read-responses.json")).unwrap();
    let mut value = fixture["perps-ticker"][0].clone();
    assert!(serde_json::from_value::<SpotTicker>(value.clone()).is_ok());
    value.as_object_mut().unwrap().remove("change");
    value.as_object_mut().unwrap().remove("changePct");
    let ticker: PerpsTicker = serde_json::from_value(value.clone()).unwrap();
    assert!(ticker.change.is_none() && ticker.change_pct.is_none());
    assert!(serde_json::from_value::<SpotTicker>(value).is_err());
}

#[test]
fn nullable_order_book_sides_and_empty_history_decimals() {
    use serde_json::json;
    use sodex_sdk::trading::{
        read_types::{PerpsOrder, SpotOrder},
        types::OrderBook,
    };
    let book: OrderBook =
        serde_json::from_value(json!({"blockHeight":1,"blockTime":2,"updateID":3,"bids":null}))
            .unwrap();
    assert!(book.bids.is_empty() && book.asks.is_empty());

    let mut order = json!({"symbol":"BTC-USD","orderID":7,"clOrdID":"funds","side":"BUY",
        "type":"MARKET","timeInForce":"IOC","status":"FILLED","executedQty":"1",
        "executedValue":"2","marginFrozen":"0","createdAt":1,"updatedAt":2,
        "price":"","origQty":null,"funds":"","positionSide":"BOTH","reduceOnly":false});
    let rows: Vec<PerpsOrder> = serde_json::from_value(json!([order])).unwrap();
    let spot: SpotOrder = serde_json::from_value(order.clone()).unwrap();
    for row in [&spot, &rows[0].spot_order] {
        assert_eq!((row.price, row.quantity, row.funds), (None, None, None));
    }
    order["price"] = json!("bad-price");
    assert!(serde_json::from_value::<SpotOrder>(order).is_err());
}
