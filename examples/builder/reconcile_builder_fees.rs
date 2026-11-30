#[path = "../common/mod.rs"]
mod common;

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    common::orders::reconcile(std::env::args().skip(1)).await
}

#[test]
fn partial_fills_are_scoped_and_fees_are_never_double_counted() {
    use serde_json::json;
    use sodex_sdk::{
        Decimal,
        trading::{
            read_types::{AccountTrade, SpotOrder},
            signing::OrderReference,
        },
    };
    let order:SpotOrder=serde_json::from_value(json!({"symbol":"BTC","orderID":3,"clOrdID":"test","side":"SELL","type":"LIMIT","timeInForce":"GTC","status":"PARTIALLY_FILLED","origQty":"5","executedQty":"2","executedValue":"20","marginFrozen":"0","createdAt":1,"updatedAt":2,"builder":{"builderID":8,"feeRate":10}})).unwrap();
    let fill = |id, symbol, coin, builder| -> AccountTrade {
        serde_json::from_value(json!({"symbol":symbol,"tradeID":id,"orderID":3,"clOrdID":"test","side":"SELL","price":"10","quantity":"1","fee":"0.1","builderFee":builder,"feeCoin":coin,"time":2,"isMaker":true})).unwrap()
    };
    let first = fill(1, "BTC", "USD", Some("0.01"));
    let second = fill(2, "BTC", "BTC", None);
    let id = OrderReference::Id(3);
    let partial =
        common::orders::matching_rows("BTC", &id, vec![order.clone()], vec![first.clone()]);
    assert!(!partial.complete());
    let report = common::orders::matching_rows(
        "BTC",
        &id,
        vec![order],
        vec![first.clone(), first, second, fill(3, "ETH", "USD", None)],
    );
    assert!(report.complete());
    let totals = report.fees_by_coin();
    assert_eq!(totals["USD"], (Decimal::new(1, 1), Decimal::new(1, 2)));
    assert_eq!(totals["BTC"], (Decimal::new(1, 1), Decimal::ZERO));
}
