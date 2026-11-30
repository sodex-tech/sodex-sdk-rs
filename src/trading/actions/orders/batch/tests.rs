use super::*;

use crate::trading::{
    signing::{
        CancelRequest, OrderBuilder, OrderKind, OrderReference, OrderRequest, PerpsBracketRequest,
        PerpsStopRequest, Side, StopOrder, StopType,
    },
    types::Symbol,
};

fn symbol() -> Symbol {
    serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/symbol.json"
    )))
    .unwrap()
}

fn place(market: Market, account: u64, id: &str, symbol: &Symbol) -> PreparedAction {
    OrderRequest {
        account_id: account,
        client_order_id: id.into(),
        side: Side::Buy,
        order: OrderKind::MarketQuantity {
            quantity: "0.001".parse().unwrap(),
        },
        reduce_only: false,
    }
    .prepare(Network::Testnet, market, symbol)
    .unwrap()
}

fn cancel(market: Market, id: &str, target: OrderReference, symbol: &Symbol) -> PreparedAction {
    CancelRequest {
        account_id: 42,
        cancel_id: Some(id.into()),
        target,
    }
    .prepare(Network::Testnet, market, symbol)
    .unwrap()
}

#[test]
fn batch_body_and_references_are_independent_of_display_fields() {
    let symbol = symbol();
    for market in [Market::Spot, Market::Perps] {
        let orders = vec![
            place(market, 42, "a", &symbol),
            place(market, 42, "b", &symbol),
        ];
        let cancels = vec![
            cancel(market, "c", OrderReference::Id(9), &symbol),
            cancel(market, "d", OrderReference::ClientId("a".into()), &symbol),
        ];
        let (order_wire, cancel_wire, cancel_refs) = match market {
            Market::Spot => (
                r#"{"accountID":42,"orders":[{"symbolID":1,"clOrdID":"a","side":1,"type":2,"timeInForce":3,"quantity":"0.001"},{"symbolID":1,"clOrdID":"b","side":1,"type":2,"timeInForce":3,"quantity":"0.001"}]}"#,
                r#"{"accountID":42,"cancels":[{"symbolID":1,"clOrdID":"c","orderID":9},{"symbolID":1,"clOrdID":"d","origClOrdID":"a"}]}"#,
                "c,d",
            ),
            Market::Perps => (
                r#"{"accountID":42,"symbolID":1,"orders":[{"clOrdID":"a","modifier":1,"side":1,"type":2,"timeInForce":3,"quantity":"0.001","reduceOnly":false,"positionSide":1},{"clOrdID":"b","modifier":1,"side":1,"type":2,"timeInForce":3,"quantity":"0.001","reduceOnly":false,"positionSide":1}]}"#,
                r#"{"accountID":42,"cancels":[{"symbolID":1,"orderID":9},{"symbolID":1,"clOrdID":"a"}]}"#,
                "9,a",
            ),
        };
        for (mut items, wire, refs) in [
            (orders, order_wire, "a,b"),
            (cancels, cancel_wire, cancel_refs),
        ] {
            let original = prepare_batch(&items).unwrap();
            items[0].replace_test_preview(Value::Null);
            items[1].replace_test_preview(
                json!({"account_id":"wrong","symbol_id":999,"cancel_id":"different"}),
            );
            let batch = prepare_batch(&items).unwrap();
            assert_eq!(batch.body(), wire);
            assert_eq!(batch.body(), original.body());
            assert_eq!(batch.payload_hash(), original.payload_hash());
            assert_eq!(batch.digest(123), original.digest(123));
            assert_eq!(batch.reference(), refs);
            assert_eq!(batch.preview()["items"][0], Value::Null);
            assert!(prepare_batch(&[batch]).is_err());
        }
    }
}

#[test]
fn batch_validates_typed_account_market_symbol_and_references() {
    let btc = symbol();
    let eth = Symbol {
        id: 2,
        ..btc.clone()
    };
    let perps = place(Market::Perps, 42, "a", &btc);
    for mut invalid in [
        place(Market::Perps, 43, "b", &btc),
        place(Market::Perps, 42, "b", &eth),
        place(Market::Perps, 42, "a", &btc),
        place(Market::Spot, 42, "b", &btc),
        cancel(Market::Perps, "b", OrderReference::Id(9), &btc),
    ] {
        invalid.replace_test_preview(perps.preview().clone());
        assert!(prepare_batch(&[perps.clone(), invalid]).is_err());
    }
    assert!(
        prepare_batch(&[
            place(Market::Spot, 42, "a", &btc),
            place(Market::Spot, 42, "b", &eth)
        ])
        .is_ok()
    );
    let repeated = cancel(Market::Spot, "same", OrderReference::Id(1), &btc);
    assert!(
        prepare_batch(&[
            repeated,
            cancel(Market::Spot, "same", OrderReference::Id(2), &eth)
        ])
        .is_err()
    );
    assert!(
        prepare_batch(&[
            cancel(Market::Perps, "c", OrderReference::Id(1), &btc),
            cancel(Market::Perps, "d", OrderReference::Id(2), &eth)
        ])
        .is_ok()
    );
}

#[test]
fn attributed_conditional_orders_sign_wire_bytes_independently_of_preview() {
    let symbol = symbol();
    let builder = Some(OrderBuilder { id: 456, fee: 10 });
    let stop = StopOrder {
        client_order_id: "sl".into(),
        stop_type: StopType::StopLoss,
        stop_price: 900.into(),
        limit_price: None,
        quantity: Some(1.into()),
    };
    let single = PerpsStopRequest {
        account_id: 5,
        side: Side::Sell,
        reduce_only: true,
        stop: stop.clone(),
    }
    .prepare_with_attribution(Network::Testnet, &symbol, builder)
    .unwrap();
    let bracket = PerpsBracketRequest {
        entry: OrderRequest {
            account_id: 5,
            client_order_id: "entry".into(),
            side: Side::Buy,
            order: OrderKind::MarketQuantity { quantity: 1.into() },
            reduce_only: false,
        },
        stops: vec![stop],
    }
    .prepare_with_attribution(Network::Testnet, &symbol, builder)
    .unwrap();
    for (mut action, expected) in [
        (
            single,
            r#"{"accountID":5,"symbolID":1,"orders":[{"clOrdID":"sl","modifier":2,"side":2,"type":2,"timeInForce":3,"quantity":"1","stopPrice":"900","stopType":1,"triggerType":2,"reduceOnly":true,"positionSide":1}],"builder":{"id":456,"fee":10}}"#,
        ),
        (
            bracket,
            r#"{"accountID":5,"symbolID":1,"orders":[{"clOrdID":"entry","modifier":3,"side":1,"type":2,"timeInForce":3,"quantity":"1","reduceOnly":false,"positionSide":1},{"clOrdID":"sl","modifier":4,"side":2,"type":2,"timeInForce":3,"quantity":"1","stopPrice":"900","stopType":1,"triggerType":2,"reduceOnly":true,"positionSide":1}],"builder":{"id":456,"fee":10}}"#,
        ),
    ] {
        let digest = action.digest(123);
        action.replace_test_preview(json!({"builder":{"id":999,"fee":0}}));
        assert_eq!(action.body(), expected);
        assert_eq!(action.digest(123), digest);
    }
}
