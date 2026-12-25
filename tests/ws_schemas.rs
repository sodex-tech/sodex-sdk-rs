#![cfg(feature = "ws")]

use serde_json::{Value, json};
use sodex_sdk::{
    ErrorKind, Market, NetworkConfig,
    trading::{
        ws::{Channel, Event, EventStream, Subscription},
        ws_types::StreamData,
    },
};

const USER: &str = "0xabcdef0000000000000000000000000000000000";

fn raw_subscription(channel: Channel, params: Value) -> sodex_sdk::Result<Subscription> {
    Subscription::new(channel, serde_json::from_value(params).unwrap())
}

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
fn subscription_builders_match_gateway_wire_shapes() {
    use Subscription as S;
    let symbols = &["BTC-USD", "ETH-USD"];
    let (user, id) = (USER.parse().unwrap(), Some(7));
    macro_rules! shapes {
        ($($request:expr => $channel:literal $(, $field:ident: $value:expr)*;)*) => {
            $(assert_eq!(json!($request.unwrap()), json!({"channel":$channel $(, (stringify!($field)):$value)*}));)*
        };
    }
    shapes! {
        S::tickers(symbols) => "ticker", symbols: symbols;
        S::mini_tickers(symbols) => "miniTicker", symbols: symbols;
        S::book_tickers(symbols) => "bookTicker", symbols: symbols;
        S::mark_prices(symbols) => "markPrice", symbols: symbols;
        S::trades(symbols) => "trade", symbols: symbols;
        S::all_tickers() => "allTicker";
        S::all_mini_tickers() => "allMiniTicker";
        S::all_book_tickers() => "allBookTicker";
        S::all_mark_prices() => "allMarkPrice";
        S::all_coin_prices() => "allCoinPrice";
        S::coin_prices(&["BTC"]) => "coinPrice", coins: ["BTC"];
        S::l2_book("BTC-USD") => "l2Book", symbol: "BTC-USD";
        S::l2_book_with_options("BTC-USD", Some(20), Some("0.100".parse().unwrap())) =>
            "l2Book", symbol: "BTC-USD",level: 20,tickSize: "0.1";
        S::l4_book("BTC-USD", Some(20)) => "l4Book", symbol: "BTC-USD",level: 20;
        S::candles("BTC-USD", "1m") => "candle", symbol: "BTC-USD",interval: "1m";
        S::account_state(user, id, Some("500ms")) =>
            "accountState", user: USER,accountID: 7,pushInterval: "500ms";
        S::account_updates(user, id) => "accountUpdate", user: USER, accountID: 7;
        S::account_order_updates(user, id, Some(symbols)) =>
            "accountOrderUpdate", user: USER,accountID: 7,symbols: symbols;
        S::account_trades(user, None, None) => "accountTrade", user: USER;
        S::account_events(user, id) => "accountEvent", user: USER, accountID: 7;
    }
}

#[test]
fn subscriptions_validate_targets_and_channel_options() {
    use Channel::*;
    use Subscription as S;
    let (user, symbol) = (USER.parse().unwrap(), "BTC-USD");
    let invalid_kind = ErrorKind::InvalidInput;
    let invalid =
        |request: sodex_sdk::Result<S>| assert_eq!(request.unwrap_err().kind, invalid_kind);
    for (channel, params) in [
        (AccountState, json!({"user":USER,"accountId":7})),
        (Trade, json!({"symbol":symbol,"symbols":[symbol]})),
        (CoinPrice, json!({"coin":"BTC","coins":["BTC"]})),
        (L2Book, json!({"symbol":symbol,"symbols":[symbol]})),
        (CoinPrice, json!({"coins":["BTC","BTC"]})),
        (Candle, json!({"symbol":symbol,"interval":"2m"})),
        (Candle, json!({"symbol":symbol})),
        (L2Book, json!({"symbol":symbol,"level":10})),
        (L2Book, json!({"symbol":symbol,"tickSize":"0"})),
    ] {
        invalid(raw_subscription(channel, params));
    }
    let names: Vec<_> = (0..1001).map(|n| format!("TARGET-{n}")).collect();
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    for count in [0, 1000, 1001] {
        let names = &names[..count];
        let invalid = Some(ErrorKind::InvalidInput);
        for (result, fail) in [
            (S::tickers(names), count != 1000),
            (S::coin_prices(names), count != 1000),
            (S::account_trades(user, None, Some(names)), count > 1000),
        ] {
            assert_eq!(result.err().map(|e| e.kind), invalid.filter(|_| fail));
        }
    }
    let empty = S::account_trades(user, None, Some(&[])).unwrap();
    assert_eq!(json!(empty)["symbols"], json!([]));
    let candle = json!({"symbol":symbol,"interval":"1D"});
    let book = json!({"symbol":symbol});
    for (channel, mut params, allowed, rejected) in [
        (Candle, candle, "2000ms", "1000ms"),
        (L2Book, book, "500ms", "2000ms"),
        (Ticker, json!({"symbols":[symbol]}), "3000ms", "500ms"),
    ] {
        params["pushInterval"] = json!(allowed);
        raw_subscription(channel, params.clone()).unwrap();
        params["pushInterval"] = json!(rejected);
        invalid(raw_subscription(channel, params));
    }
    for level in [10, 20, 100, 500, 1000] {
        S::l4_book(symbol, Some(level)).unwrap();
    }
    invalid(S::l4_book(symbol, Some(25)));
    let params = |value| json!({"symbols":[symbol],"pushInterval":value});
    raw_subscription(Ticker, params(Value::Null)).unwrap();
    invalid(raw_subscription(Ticker, params(json!(500))));
    for (request, expected) in [
        (
            S::l2_book(symbol).unwrap().with_push_interval("500ms"),
            "500ms",
        ),
        (
            S::candles(symbol, "1m")
                .unwrap()
                .with_push_interval("2000ms"),
            "2000ms",
        ),
        (
            S::tickers(&[symbol]).unwrap().with_push_interval("1000ms"),
            "1000ms",
        ),
    ] {
        assert_eq!(json!(request.unwrap())["pushInterval"], expected);
    }
    invalid(S::l2_book(symbol).unwrap().with_push_interval("2000ms"));
    invalid(S::trades(&[symbol]).unwrap().with_push_interval("1000ms"));
}

#[test]
fn stream_start_validates_final_command_and_unknown_pushes_keep_the_payload() {
    use Channel::*;
    let config = NetworkConfig::default();
    let valid = Subscription::l2_book("BTC-USD").unwrap();
    let large = Subscription::l2_book(&"é".repeat(16 * 1024)).unwrap();
    for (mut request, channel, diagnostic) in [
        (valid, Candle, "candle interval"),
        (large, L2Book, "32768 bytes"),
    ] {
        request.channel = channel;
        let result = EventStream::subscribe(&config, Market::Perps, request);
        let error = result.err().unwrap();
        assert_eq!(error.kind, ErrorKind::InvalidInput);
        assert!(error.message.contains(diagnostic), "{error}");
    }
    let data = json!({"futureField":42});
    assert!(
        matches!(decode(Market::Perps, "trade", "future", data.clone()).unwrap(),
        StreamData::Unknown(raw) if raw == data)
    );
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
    let mut by_funds = order.clone();
    by_funds["p"] = json!("");
    by_funds["q"] = json!("");
    by_funds["F"] = json!("15");
    let batch = json!([order, by_funds]);
    for market in [Market::Spot, Market::Perps] {
        let (normal, empty) =
            match decode(market, "accountOrderUpdate", "update", batch.clone()).unwrap() {
                StreamData::SpotAccountOrders(rows) => (
                    rows[0].spot_order_update.spot_order.price,
                    rows[1].spot_order_update.spot_order.clone(),
                ),
                StreamData::PerpsAccountOrders(rows) => (
                    rows[0].perps_order_update.perps_order.spot_order.price,
                    rows[1].perps_order_update.perps_order.spot_order.clone(),
                ),
                _ => panic!("expected account orders"),
            };
        assert_eq!(normal, sodex_sdk::Decimal::from(20));
        assert_eq!(
            (empty.price, empty.quantity),
            (sodex_sdk::Decimal::ZERO, sodex_sdk::Decimal::ZERO)
        );
        assert_eq!(empty.funds, Some(15.into()));
    }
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
    assert!(
        matches!(decode(Market::Perps, "l2Book", "update", depth.clone()).unwrap(), StreamData::Unknown(raw) if raw == depth)
    );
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
