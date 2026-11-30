#![cfg(feature = "ws")]

use serde_json::{Value, json};
use sodex_sdk::{
    ErrorKind, Market,
    trading::{ws::Event, ws_types::StreamData},
};

fn decode(market: Market, channel: &str, kind: &str, data: Value) -> sodex_sdk::Result<StreamData> {
    Event::Data {
        channel: channel.into(),
        kind: kind.into(),
        data,
    }
    .typed_data(market)
    .map(Option::unwrap)
}

#[test]
fn live_market_and_account_pushes_decode_by_channel() {
    let samples: Vec<Value> =
        serde_json::from_str(include_str!("fixtures/ws-schema-live.json")).unwrap();
    for sample in samples {
        let market = serde_json::from_value(sample["market"].clone()).unwrap();
        let channel = sample["channel"].as_str().unwrap();
        let kind = sample["kind"].as_str().unwrap();
        let result = decode(market, channel, kind, sample["data"].clone())
            .unwrap_or_else(|err| panic!("{market:?} {channel}: {err}"));
        assert!(!matches!(result, StreamData::Unknown(_)), "{channel}");
    }
}

#[test]
fn account_and_depth_updates_support_version_differences_and_validate_payloads() {
    let trade = json!({"E":1,"T":1,"t":3,"s":"BTC-USD","S":"BUY","p":"30","q":"2"});
    let StreamData::Trades(trades) =
        decode(Market::Perps, "trade", "update", json!([trade])).unwrap()
    else {
        panic!("expected trades")
    };
    assert_eq!(trades[0].trade.trade_id, 3);
    let perps_trade = json!({"E":1,"T":1,"t":3,"s":"BTC-USD","i":7,"c":"client","S":"BUY","p":"30","q":"2","f":"0","m":false,"d":"LONG"});
    assert!(matches!(
        decode(
            Market::Perps,
            "accountTrade",
            "update",
            json!([perps_trade])
        )
        .unwrap(),
        StreamData::PerpsAccountTrades(_)
    ));
    let mut spot_trade = perps_trade;
    spot_trade.as_object_mut().unwrap().remove("d");
    assert!(matches!(
        decode(Market::Spot, "accountTrade", "update", json!([spot_trade])).unwrap(),
        StreamData::SpotAccountTrades(_)
    ));

    let order = json!({"E":1,"T":2,"s":"BTC-USD","i":3,"c":"client","S":"BUY","o":"LIMIT","f":"GTC","p":"20","q":"3","X":"NEW","z":"0","v":"0","M":"2","ps":"BOTH","R":false});
    assert!(matches!(
        decode(
            Market::Perps,
            "accountOrderUpdate",
            "update",
            json!([order])
        )
        .unwrap(),
        StreamData::PerpsAccountOrders(_)
    ));
    let mut spot_order = order;
    spot_order.as_object_mut().unwrap().remove("ps");
    spot_order.as_object_mut().unwrap().remove("R");
    assert!(matches!(
        decode(
            Market::Spot,
            "accountOrderUpdate",
            "update",
            json!([spot_order])
        )
        .unwrap(),
        StreamData::SpotAccountOrders(_)
    ));

    let state: Value = serde_json::from_str(include_str!("fixtures/read-responses.json")).unwrap();
    assert!(matches!(
        decode(
            Market::Perps,
            "accountState",
            "snapshot",
            state["perps-state"].clone()
        )
        .unwrap(),
        StreamData::PerpsAccountState(_)
    ));
    let account = json!({"E":1,"h":2,"B":null,"TO":null});
    let StreamData::SpotAccountUpdate(update) =
        decode(Market::Spot, "accountUpdate", "update", account.clone()).unwrap()
    else {
        panic!("expected account update")
    };
    assert!(update.balances.is_empty() && update.block_time.is_none());
    assert!(matches!(
        decode(Market::Perps, "accountUpdate", "update", account).unwrap(),
        StreamData::PerpsAccountUpdate(_)
    ));

    let liquidation =
        json!({"type":"liquidation","lid":1,"aid":2,"av":"0","mm":"CROSS","B":[],"P":[]});
    assert!(matches!(
        decode(Market::Perps, "accountEvent", "update", liquidation).unwrap(),
        StreamData::Liquidation(_)
    ));
    let unknown = json!({"type":"newEvent"});
    assert!(
        matches!(decode(Market::Perps,"accountEvent","update",unknown.clone()).unwrap(),StreamData::Unknown(raw) if raw==unknown)
    );
    assert!(
        Event::Connected
            .typed_data(Market::Perps)
            .unwrap()
            .is_none()
    );

    let depth = json!({"s":"BTC-USD","U":7,"u":8,"E":2,"a":[["10","0"]],"b":[]});
    let StreamData::DepthUpdate(update) = decode(Market::Perps, "l4Book", "update", depth).unwrap()
    else {
        panic!("expected depth update")
    };
    assert_eq!(update.depth_update.first_update_id, 7);
    assert_eq!(
        decode(
            Market::Perps,
            "l4Book",
            "update",
            json!({"s":"BTC-USD","u":8})
        )
        .unwrap_err()
        .kind,
        ErrorKind::DecodeFailed
    );
}
