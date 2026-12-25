#![cfg(feature = "http")]

use alloy::signers::local::PrivateKeySigner;
use http_body_util::Full;
use hyper::{
    Method, Request, Response,
    body::{Bytes, Incoming},
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use sodex_sdk::{
    Address, Decimal, ErrorKind, Market, Network, NetworkConfig,
    trading::{
        AccountQuery, HistoryQuery, TradingClient,
        trader::{MarketData, OrderLookup, OrderRef},
    },
};
use std::convert::Infallible;
use tokio::net::TcpListener;

async fn serve_routes<'a>(
    listener: &TcpListener,
    routes: impl IntoIterator<Item = (&'a str, Value)>,
) {
    for (route, response) in routes {
        let (socket, _) = listener.accept().await.unwrap();
        let handler = service_fn(|request: Request<Incoming>| {
            assert_eq!(request.method(), Method::GET);
            assert_eq!(
                request
                    .uri()
                    .path_and_query()
                    .unwrap()
                    .as_str()
                    .trim_end_matches('?'),
                route
            );
            let response = Response::new(Full::new(Bytes::from(response.to_string())));
            async { Ok::<_, Infallible>(response) }
        });
        hyper::server::conn::http1::Builder::new()
            .keep_alive(false)
            .serve_connection(TokioIo::new(socket), handler)
            .await
            .unwrap();
    }
}

async fn test_gateway(max_response_bytes: usize) -> (TcpListener, TradingClient) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = NetworkConfig::default()
        .with_gateway(&format!("http://{}", listener.local_addr().unwrap()))
        .unwrap()
        .with_max_response_bytes(max_response_bytes)
        .unwrap();
    (listener, TradingClient::new(config).unwrap())
}

fn response_data(data: Value) -> Value {
    json!({"code":0,"data":data})
}

#[tokio::test]
async fn public_user_and_account_reads_follow_gateway_contracts() {
    use ErrorKind::{BusinessRejected, ConnectionFailed, DecodeFailed};
    let (listener, client) = test_gateway(64 * 1024).await;
    let user = Address::repeat_byte(0x11);
    let timestamp = 1_800_352_800_000_u64;
    let query = HistoryQuery::default();
    let lang = &[("lang", "en")];
    let round_trip = |data: Value| (response_data(data.clone()), Ok(data));
    let failure = |code, detail, kind| (json!({"code":code,"error":detail}), Err((kind, detail)));
    let rejected = |detail| failure(-1, detail, BusinessRejected);
    let invalid = |reply| (reply, Err((DecodeFailed, "")));
    let wrong_shape = || invalid(response_data(json!(false)));
    macro_rules! check {
        ($path:expr => $read:expr; $cases:expr) => {{
            let path = $path;
            for (reply, expected) in $cases {
                let read = async { Ok::<Value, sodex_sdk::Error>($read) };
                let route = [(path.as_ref(), reply)];
                let (_, result) = tokio::join!(serve_routes(&listener, route), read);
                match expected {
                    Ok(value) => assert_eq!(result.unwrap(), value, "{path}"),
                    Err((kind, detail)) => {
                        let error = result.unwrap_err();
                        assert_eq!(error.kind, kind, "{path}: {error}");
                        assert_eq!(error.http_status, None);
                        assert!(error.message.contains(detail), "{path}: {error}");
                    }
                }
            }
        }};
    }

    let article = json!({"id":7,"externalId":"exchange","style":"notice","title":"Market update",
        "label_names":["trading"],"startTime":1,"endTime":2,"createdAt":3,"updatedAt":4});
    let list = |articles| response_data(json!({"articles":articles,"page":1,"size":2,"count":2}));
    check! { "/api/v1/announcements" => json!(client.announcement_list(&[]).await?.articles); [
        (list(json!([article, null])), Ok(json!([article]))),
        rejected("announcements unavailable"), invalid(list(json!({}))),
    ] };
    let mut detail = article;
    detail["body"] = json!("Maintenance complete");
    detail["label_names"] = Value::Null;
    let mut normalized = detail.clone();
    normalized["label_names"] = json!([]);
    check! { "/api/v1/announcements/detail/7?lang=en" => json!(client.announcement_detail(7, lang).await?); [
        (response_data(detail), Ok(normalized)), wrong_shape(),
    ] };
    let unsigned = i64::MAX as u64 + 1;
    check! { format!("/api/v1/announcements/detail/{unsigned}?lang=en") => json!(client.announcement_detail(unsigned, lang).await?); [rejected("announcement not found")] };

    let liquidations = json!([{"accountID":42,"liquidator":1,"accountValue":"200","marginMode":"CROSS","timestamp":123,
        "balances":[{"id":1,"coin":"USD","amount":"200","price":"1","marginRatio":"0.8","collateralValue":"160"},
                    {"id":2,"coin":"BTC","amount":"0.01","price":"20000"}],
        "positions":[{"symbol":"BTC-USD","side":"LONG","size":"1","markPrice":"2","liquidationPrice":"3","unrealizedPnL":"-10","maintenanceMargin":"8"},
                     {"symbol":"ETH-USD","side":"SHORT","size":"2","markPrice":"3","liquidationPrice":"4"}]}]);
    check! { format!("/api/v1/perps/accounts/{user}/liquidations") => json!(client.perps_liquidations(user, &query).await?); [
        round_trip(liquidations), rejected("account not found"), invalid(response_data(json!({}))),
    ] };
    check! { "/api/v1/perps/markets/BTC-USD/klines?interval=1m" => json!(client.market_candles(Market::Perps, "BTC-USD", "1m", &query).await?);
    [failure(500, "quotation upstream timed out", ConnectionFailed)] };
    check! { "/api/v1/perps/markets/tickers?symbol=DEMO" => json!(client.perps_tickers(Some("DEMO")).await?); [
        rejected("internal server error: symbol not found"),
        failure(-1, "internal server error: state unavailable", ConnectionFailed),
    ] };
    check! { format!("/api/v1/user/{user}/evm-balances") => json!(client.evm_balances(user).await?); [
        round_trip(json!({"balances":[{"coin":"USDC","total":"1"}]})),
        rejected("user not found"), failure(-1, "failed to query EVM balances", ConnectionFailed),
        wrong_shape(),
    ] };

    let hours = json!({"market":"US","timezone":"America/New_York","referenceTimestamp":timestamp,
        "weekStartDate":"2027-01-18","weekEndDate":"2027-01-24","currentSession":"PRE_MARKET","holidayCalendarYear":2027,
        "tradingHours":[{"tradingDate":"2027-01-18","isHoliday":true,"holidayName":"Martin Luther King Jr. Day","sessions":[]},
        {"tradingDate":"2027-01-19","isHoliday":false,"sessions":[{"session":"PRE_MARKET","startTimestamp":1800349200000_i64,"endTimestamp":1800369000000_i64}]}]});
    let next = json!({"coin":"CXMT","market":"CN","tradingDate":"2027-01-20","tradingStartTimestamp":1800405000000_i64});
    check! { format!("/api/v1/public/trading-hours?market=US&timestamp={timestamp}") => json!(client.trading_hours("US", timestamp).await?);
    [round_trip(hours), rejected("unsupported market"), wrong_shape()] };
    check! { format!("/api/v1/public/next-trading-day?type=vault&coin=CXMT&timestamp={timestamp}") => json!(client.next_trading_day("CXMT", timestamp).await?);
    [round_trip(next), rejected("vault coin not found"), wrong_shape()] };
    check! { "/api/v1/time" => json!(client.server_time().await?); [
        (json!({"code":0,"timestamp":timestamp}), Ok(json!(timestamp))),
        rejected("time unavailable"), invalid(response_data(json!(999))),
    ] };
    check! { "/api/v1/status" => json!(client.trading_status().await?); [
        round_trip(json!("RECOVERING")), rejected("status unavailable"), invalid(response_data(json!({"status":"NORMAL"}))),
    ] };

    let fee = json!({"makerFeeRate":"0.0002","takerFeeRate":"0.0005","feeTier":1,"stakingTier":2,"makerRebateTier":0,"feeDiscount":"0.1"});
    check! { format!("/api/v1/user/{user}/fee-rate?market=spot") => json!(client.user_fee_rate(Market::Spot, user, None).await?); [round_trip(fee.clone())] };
    let mut bad_fee = fee.clone();
    bad_fee["makerFeeRate"] = json!({});
    check! { format!("/api/v1/user/{user}/fee-rate?market=perps&symbol=BTC-USD") => json!(client.user_fee_rate(Market::Perps, user, Some("BTC-USD")).await?);
    [round_trip(fee), rejected("user not found"), invalid(response_data(bad_fee))] };
    let keys = format!("/api/v1/spot/accounts/{user}/api-keys?accountID=42");
    let key = json!({"name":"desk+alpha","type":"standard","publicKey":user,"expiresAt":0});
    let filtered = format!("{keys}&name=desk%2Balpha");
    check! { keys => json!(client.account_api_keys(Market::Spot, user, Some(42), None).await?); [round_trip(json!([]))] };
    check! { filtered => json!(client.account_api_keys(Market::Spot, user, Some(42), Some("desk+alpha")).await?); [
        round_trip(json!([key])), rejected("account not found"), invalid(response_data(json!({}))),
    ] };

    let spot = include_str!("fixtures/testnet-spot-symbols.json");
    let perps = include_str!("fixtures/testnet-perps-symbols.json");
    for (market, fixture) in [(Market::Spot, spot), (Market::Perps, perps)] {
        let sample = &serde_json::from_str::<Value>(fixture).unwrap()["data"][0];
        let name = sample["name"].as_str().unwrap();
        check! { format!("/api/v1/{}/markets/symbols?symbol={name}", market.name()) => match market {
            Market::Spot => json!(client.spot_symbols(Some(name)).await?[0].rules.name),
            Market::Perps => json!(client.perps_symbols(Some(name)).await?[0].rules.name),
        }; [(response_data(json!([sample])), Ok(json!(name))),
            rejected("symbol not found"), invalid(response_data(json!([{}])))] };
    }
}

#[tokio::test]
async fn history_queries_send_only_parameters_supported_by_the_endpoint() {
    use AccountQuery::*;
    use Market::{Perps, Spot};

    let (listener, client) = test_gateway(4096).await;
    let user = Address::repeat_byte(0x11);
    let query = HistoryQuery {
        account_id: Some(42),
        symbol: Some("BTC-USD"),
        limit: Some(25),
        start_time: Some(1000),
        end_time: Some(2000),
        include_twaps: Some(true),
        include_dcas: Some(false),
        include_funds: Some(true),
    };
    let bounded = "accountID=42&symbol=BTC-USD&limit=25&startTime=1000&endTime=2000";
    let history = format!("{bounded}&includeTwaps=true&includeDcas=false");
    let funds = format!("{history}&includeFunds=true");
    for (market, kind, endpoint, params) in [
        (Spot, State, "state", "accountID=42"),
        (Spot, Orders, "orders", "accountID=42&symbol=BTC-USD"),
        (Perps, TwapHistory, "twaps/history", "accountID=42&limit=25"),
        (Perps, Fundings, "fundings", bounded),
        (Spot, Trades, "trades", &funds),
        (Perps, Trades, "trades", &history),
    ] {
        let path = format!(
            "/api/v1/{}/accounts/{user}/{endpoint}?{params}",
            market.name()
        );
        let serve = serve_routes(&listener, [(path.as_str(), response_data(json!([])))]);
        let (_, result) = tokio::join!(serve, client.account_json(market, user, kind, &query));
        assert_eq!(result.unwrap(), json!([]), "{path}");
    }
}

#[tokio::test]
async fn resolve_symbol_searches_catalog_after_symbol_not_found_rejection() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = NetworkConfig::default()
        .with_gateway(&format!("http://{}", listener.local_addr().unwrap()))
        .unwrap();
    let client = TradingClient::new(config).unwrap();
    let catalog: Value =
        serde_json::from_str(include_str!("fixtures/testnet-perps-symbols.json")).unwrap();
    let route = "/api/v1/perps/markets/symbols";
    let miss = json!({"code": -1, "error": "market lookup: Symbol Not Found"});
    let routes = [
        ("/api/v1/perps/markets/symbols?symbol=btc-usd", miss.clone()),
        (route, catalog.clone()),
        ("/api/v1/perps/markets/symbols?symbol=unknown", miss),
        (route, catalog),
    ];
    tokio::join!(serve_routes(&listener, routes), async {
        let symbol = client
            .resolve_symbol(Market::Perps, "btc-usd")
            .await
            .unwrap();
        assert_eq!(symbol.name, "BTC-USD");
        let err = client
            .resolve_symbol(Market::Perps, "unknown")
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::InvalidInput);
        assert_eq!(err.message, "unknown perps symbol unknown");
    });
}

#[tokio::test]
async fn typed_queries_observe_gateway_routes_fields_and_errors() {
    let samples: Value =
        serde_json::from_str(include_str!("fixtures/read-responses.json")).unwrap();
    let spot: Value =
        serde_json::from_str(include_str!("fixtures/testnet-spot-symbols.json")).unwrap();
    let perps: Value =
        serde_json::from_str(include_str!("fixtures/testnet-perps-symbols.json")).unwrap();
    let data = |name: &str| json!({"code":0,"data":samples[name]});
    let owner = Address::repeat_byte(0x11);
    let balances = format!("/api/v1/spot/accounts/{owner}/balances?accountID=42");
    let state = format!("/api/v1/perps/accounts/{owner}/state?accountID=42");
    let mut raw_candles = data("perps-candles");
    raw_candles["data"][0]["extension"] = json!("future-field");
    let orders: Value =
        serde_json::from_str(include_str!("fixtures/testnet-account-orders.json")).unwrap();
    let spot_orders = format!("/api/v1/spot/accounts/{owner}/orders?accountID=42&symbol=BTC-USD");
    let perps_orders = format!("/api/v1/perps/accounts/{owner}/orders?accountID=42&symbol=BTC-USD");
    let spot_history = spot_orders.replace("orders?", "orders/history?");
    let perps_history = perps_orders.replace("orders?", "orders/history?");
    let range = HistoryQuery {
        limit: Some(25),
        start_time: Some(1000),
        end_time: Some(2000),
        ..Default::default()
    };
    let routes = [
        ("/api/v1/spot/markets/symbols", spot.clone()),
        ("/api/v1/perps/markets/symbols", perps.clone()),
        (
            "/api/v1/perps/markets/tickers?symbol=BTC-USD",
            data("perps-ticker"),
        ),
        (
            "/api/v1/perps/markets/BTC-USD/klines?limit=25&startTime=1000&endTime=2000&interval=1m",
            data("perps-candles"),
        ),
        (
            "/api/v1/perps/markets/BTC-USD/trades?limit=5",
            data("perps-trades"),
        ),
        (
            "/api/v1/perps/markets/BTC-USD/klines?interval=1m",
            raw_candles.clone(),
        ),
        (
            "/api/v1/perps/markets/BTC-USD/klines?interval=1m",
            raw_candles,
        ),
        (balances.as_str(), data("spot-balances")),
        (state.as_str(), data("perps-state")),
        (
            "/api/v1/perps/markets/tickers?symbol=BTC-USD",
            json!({"code":-1,"error":"disabled market"}),
        ),
        (
            "/api/v1/perps/markets/tickers?symbol=BTC-USD",
            data("perps-candles"),
        ),
        (&spot_orders, orders["spot-orders"]["response"].clone()),
        (&perps_orders, orders["perps-orders"]["response"].clone()),
        (&spot_history, orders["spot-history"]["response"].clone()),
        (&perps_history, orders["perps-history"]["response"].clone()),
        (
            &perps_orders,
            json!({"code":-1,"error":"account unavailable"}),
        ),
        (&spot_history, json!({"code":0,"data":{}})),
    ];
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = NetworkConfig::new(Network::Testnet)
        .with_gateway(&format!("http://{}", listener.local_addr().unwrap()))
        .unwrap();
    let client = TradingClient::new(config).unwrap();
    let gateway = serve_routes(&listener, routes);
    let consumer = async {
        let symbol = "BTC-USD";
        assert_eq!(
            client.spot_symbols(None).await.unwrap()[0].base_coin_id,
            spot["data"][0]["baseCoinID"].as_u64().unwrap()
        );
        assert_eq!(
            u64::from(client.perps_symbols(None).await.unwrap()[0].max_leverage),
            perps["data"][0]["maxLeverage"].as_u64().unwrap()
        );
        assert_eq!(
            client.perps_tickers(Some(symbol)).await.unwrap()[0]
                .mark_price
                .to_string(),
            "60019"
        );
        assert_eq!(
            client
                .market_candles(Market::Perps, symbol, "1m", &range)
                .await
                .unwrap()[0]
                .start_timestamp,
            1796021580000
        );
        assert_eq!(
            client
                .market_trades(Market::Perps, symbol, Some(5))
                .await
                .unwrap()[0]
                .trade_id,
            101
        );
        let history = HistoryQuery::default();
        let raw = client
            .candles_json(Market::Perps, symbol, "1m", &history)
            .await
            .unwrap();
        assert_eq!(raw[0]["extension"], "future-field");
        assert_eq!(
            client
                .candles(Market::Perps, symbol, "1m", &history)
                .await
                .unwrap(),
            raw
        );
        let query = HistoryQuery {
            account_id: Some(42),
            ..Default::default()
        };
        assert_eq!(
            client.spot_balances(owner, &query).await.unwrap().balances[0].coin,
            "vUSDC"
        );
        assert_eq!(
            client
                .perps_account_state(owner, &query)
                .await
                .unwrap()
                .account_id,
            42
        );
        let err = client.perps_tickers(Some(symbol)).await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::BusinessRejected);
        assert!(err.message.contains("disabled market"));
        assert_eq!(
            client.perps_tickers(Some(symbol)).await.unwrap_err().kind,
            ErrorKind::DecodeFailed
        );
        let key = PrivateKeySigner::from_slice(&[0x22; 32]).unwrap();
        let trader = client.trader(42, &key);
        let query = HistoryQuery {
            symbol: Some(symbol),
            ..Default::default()
        };
        assert!(
            matches!(trader.spot().open_orders(owner, query.clone()).await.unwrap(), MarketData::Spot(snapshot) if snapshot.block_time == 0 && snapshot.orders.is_empty())
        );
        assert!(
            matches!(trader.perps().open_orders(owner, query.clone()).await.unwrap(), MarketData::Perps(snapshot) if snapshot.block_height == 0 && snapshot.orders.is_empty())
        );
        assert!(
            matches!(trader.spot().order_history(owner, query.clone()).await.unwrap(), MarketData::Spot(rows) if rows.is_empty())
        );
        assert!(
            matches!(trader.perps().order_history(owner, query.clone()).await.unwrap(), MarketData::Perps(rows) if rows.is_empty())
        );
        assert_eq!(
            trader
                .perps()
                .open_orders(owner, query.clone())
                .await
                .unwrap_err()
                .kind,
            ErrorKind::BusinessRejected
        );
        assert_eq!(
            trader
                .spot()
                .order_history(owner, query)
                .await
                .unwrap_err()
                .kind,
            ErrorKind::DecodeFailed
        );
    };
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(gateway, consumer);
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn order_lookup_resolves_names_and_propagates_catalog_and_decode_errors() {
    for (market, canonical, fixture) in [
        (
            Market::Spot,
            "TESTBTC_vUSDC",
            include_str!("fixtures/testnet-spot-symbols.json"),
        ),
        (
            Market::Perps,
            "BTC-USD",
            include_str!("fixtures/testnet-perps-symbols.json"),
        ),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let config = NetworkConfig::new(Network::Testnet)
            .with_gateway(&format!("http://{}", listener.local_addr().unwrap()))
            .unwrap();
        let client = TradingClient::new(config).unwrap();
        let owner = Address::repeat_byte(0x11);
        let prefix = format!("/api/v1/{}", market.name());
        let symbols = format!("{prefix}/markets/symbols");
        let orders = format!("{prefix}/accounts/{owner}/orders");
        let open = format!("{orders}?accountID=42&symbol={canonical}");
        let funds = if market == Market::Spot {
            "&includeFunds=true"
        } else {
            ""
        };
        let history = format!(
            "{orders}/history?accountID=42&symbol={canonical}&limit=500&includeTwaps=true&includeDcas=true{funds}"
        );
        let data = |payload: Value| json!({"code":0, "data":payload});
        let snapshot = |rows: Value| data(json!({"blockHeight":1, "blockTime":2, "orders":rows}));
        let order = json!({"symbol":canonical,"orderID":101,"clOrdID":"maker","side":"BUY",
            "type":"LIMIT","timeInForce":"GTC","status":"NEW","executedQty":"0",
            "executedValue":"0","marginFrozen":"0","createdAt":1,"updatedAt":2,
            "positionSide":"BOTH","reduceOnly":false});
        let mut malformed = order.clone();
        malformed["orderID"] = json!("102");
        let mut missing = order.clone();
        missing.as_object_mut().unwrap().remove("symbol");
        let mut invalid_symbols = vec![missing];
        for symbol in [Value::Null, json!(17), json!("ANOTHER"), json!("")] {
            let mut row = order.clone();
            row["symbol"] = symbol;
            invalid_symbols.push(row);
        }
        let routes = [
            (symbols.as_str(), serde_json::from_str(fixture).unwrap()),
            (open.as_str(), snapshot(json!([order]))),
            (&open, snapshot(Value::Null)),
            (&history, data(json!([order]))),
            (&open, snapshot(json!([]))),
            (&history, data(json!([]))),
            (&open, snapshot(json!([order, malformed]))),
            (&open, snapshot(json!([]))),
            (&history, data(json!([malformed]))),
            (&open, data(json!({"blockHeight":1,"blockTime":2}))),
            (&open, snapshot(json!(invalid_symbols))),
            (&history, data(json!(invalid_symbols))),
            (&open, snapshot(json!([invalid_symbols[0]]))),
            (&open, snapshot(json!([invalid_symbols[1]]))),
            (&open, snapshot(json!([invalid_symbols[2]]))),
            (
                &open,
                snapshot(json!([invalid_symbols[3], invalid_symbols[4]])),
            ),
            (
                &history,
                data(json!([invalid_symbols[3], invalid_symbols[4]])),
            ),
            (&symbols, data(json!([]))),
            (&open, json!({"code":-1,"error":"invalid symbol"})),
        ];
        let consumer = async {
            let key = PrivateKeySigner::from_slice(&[0x22; 32]).unwrap();
            let trader = client.trader(42, &key).market(market);
            let name = canonical.to_ascii_lowercase();
            let id = OrderRef::Id(101);
            let by_client_id = OrderRef::client_id("maker");
            // Cold and warm lookups must send the same canonical name. Only the first loads the catalog.
            for target in [&id, &by_client_id] {
                let result = trader.find_order(owner, &name, target).await.unwrap();
                assert!(matches!(result, OrderLookup::Found(row) if row.common().order_id == 101));
            }
            let handle = trader.instrument(&name).await.unwrap();
            let empty = trader.find_order(owner, &handle, &id).await.unwrap();
            assert!(
                matches!(empty, OrderLookup::Unconfirmed {symbol, history_limit:500} if symbol == canonical)
            );
            // Decode the whole page, including rows after an apparent match.
            for _ in 0..3 {
                let error = trader.find_order(owner, &name, &id).await.unwrap_err();
                assert_eq!(error.kind, ErrorKind::DecodeFailed);
            }
            assert!(
                client
                    .find_order(market, owner, 42, canonical, &id)
                    .await
                    .unwrap()
                    .is_none()
            );
            for _ in 0..3 {
                assert_eq!(
                    trader
                        .find_order(owner, &handle, &id)
                        .await
                        .unwrap_err()
                        .kind,
                    ErrorKind::DecodeFailed
                );
            }
            assert!(matches!(
                trader
                    .find_order(owner, &handle, &by_client_id)
                    .await
                    .unwrap(),
                OrderLookup::Unconfirmed { .. }
            ));
            client.refresh_instruments(market).await.unwrap();
            let absent = trader.find_order(owner, &name, &id).await.unwrap_err();
            assert_eq!(absent.kind, ErrorKind::InvalidInput);
            let stale = trader.find_order(owner, &handle, &id).await.unwrap_err();
            assert_eq!(stale.kind, ErrorKind::BusinessRejected);
        };
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            tokio::join!(serve_routes(&listener, routes), consumer);
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn invalid_order_references_fail_before_any_request() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = NetworkConfig::default()
        .with_gateway(&format!("http://{}", listener.local_addr().unwrap()))
        .unwrap();
    let client = TradingClient::new(config).unwrap();
    let key = PrivateKeySigner::from_slice(&[0x22; 32]).unwrap();
    let owner = key.address();
    let lookups = async {
        for market in [Market::Spot, Market::Perps] {
            let trader = client.trader(42, &key).market(market);
            for target in [
                OrderRef::client_id(""),
                OrderRef::client_id("   "),
                OrderRef::Id(0),
            ] {
                assert_eq!(
                    client
                        .find_order(market, owner, 42, "BTC-USD", &target)
                        .await
                        .unwrap_err()
                        .kind,
                    ErrorKind::InvalidInput
                );
                assert_eq!(
                    trader
                        .find_order(owner, "BTC-USD", &target)
                        .await
                        .unwrap_err()
                        .kind,
                    ErrorKind::InvalidInput
                );
            }
        }
    };
    tokio::select! {
        _ = listener.accept() => panic!("invalid lookup connected to the gateway"),
        () = lookups => {}
    }
}

#[tokio::test]
async fn concurrent_cold_instrument_reads_share_one_failed_request() {
    use std::time::Duration;
    use tokio::task::JoinSet;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = NetworkConfig::default()
        .with_gateway(&format!("http://{}", listener.local_addr().unwrap()))
        .unwrap();
    let client = TradingClient::new(config).unwrap();
    let mut callers = JoinSet::new();
    for _ in 0..5 {
        let client = client.clone();
        callers.spawn(async move { client.instrument(Market::Perps, "BTC-USD").await });
    }
    let route = "/api/v1/perps/markets/symbols";
    let mut requests = 0;
    let server = async {
        loop {
            serve_routes(
                &listener,
                [(route, json!({"code":-1, "error":"catalog unavailable"}))],
            )
            .await;
            requests += 1;
        }
    };
    tokio::select! {
        () = server => unreachable!(),
        () = async {
            while let Some(result) = callers.join_next().await {
                let error = result.unwrap().unwrap_err();
                assert_eq!(error.kind, ErrorKind::BusinessRejected);
                assert!(error.message.contains("catalog unavailable"));
            }
        } => {}
        () = tokio::time::sleep(Duration::from_secs(5)) => panic!("cold lookups stalled"),
    }
    assert_eq!(requests, 1);

    // A later call can retry after the failed flight has finished.
    let catalog =
        serde_json::from_str(include_str!("fixtures/testnet-perps-symbols.json")).unwrap();
    let (_, retry) = tokio::join!(
        serve_routes(&listener, [(route, catalog)]),
        client.instrument(Market::Perps, "BTC-USD")
    );
    retry.unwrap();
}

#[tokio::test]
async fn warm_instrument_lookup_can_read_during_catalog_refresh() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = NetworkConfig::default()
        .with_gateway(&format!("http://{}", listener.local_addr().unwrap()))
        .unwrap();
    let client = TradingClient::new(config).unwrap();
    let catalog =
        serde_json::from_str(include_str!("fixtures/testnet-perps-symbols.json")).unwrap();
    let (_, first) = tokio::join!(
        serve_routes(&listener, [("/api/v1/perps/markets/symbols", catalog)]),
        client.instrument(Market::Perps, "BTC-USD")
    );
    first.unwrap();
    let refreshing = client.clone();
    let refresh = tokio::spawn(async move { refreshing.refresh_instruments(Market::Perps).await });
    let (socket, _) = listener.accept().await.unwrap();
    assert_eq!(socket.peek(&mut [0]).await.unwrap(), 1);
    tokio::time::timeout(
        std::time::Duration::from_secs(1),
        client.instrument(Market::Perps, "btc-usd"),
    )
    .await
    .expect("warm lookup blocked by refresh")
    .unwrap();
    // Publish a newer, empty catalog before releasing the older refresh response.
    let (_, newer) = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        tokio::join!(
            serve_routes(
                &listener,
                [("/api/v1/perps/markets/symbols", json!({"code":0,"data":[]}))]
            ),
            client.refresh_instruments(Market::Perps)
        )
    })
    .await
    .unwrap();
    newer.unwrap();
    let handler = service_fn(|_: Request<Incoming>| async {
        Ok::<_, Infallible>(Response::new(Full::new(Bytes::from_static(
            include_bytes!("fixtures/testnet-perps-symbols.json"),
        ))))
    });
    hyper::server::conn::http1::Builder::new()
        .keep_alive(false)
        .serve_connection(TokioIo::new(socket), handler)
        .await
        .unwrap();
    refresh.await.unwrap().unwrap();
    assert_eq!(
        client
            .instrument(Market::Perps, "btc-usd")
            .await
            .unwrap_err()
            .kind,
        ErrorKind::InvalidInput
    );
}

#[tokio::test]
async fn trading_read_stops_at_the_byte_limit_before_the_final_chunk() {
    use tokio::io::AsyncWriteExt;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = NetworkConfig::default()
        .with_gateway(&format!("http://{}", listener.local_addr().unwrap()))
        .unwrap()
        .with_max_response_bytes(16)
        .unwrap();
    let client = TradingClient::new(config).unwrap();
    let read = tokio::spawn(async move { client.symbols(Market::Spot).await });
    let (mut socket, _) = listener.accept().await.unwrap();
    assert_eq!(socket.peek(&mut [0]).await.unwrap(), 1);
    socket.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n9\r\n         \r\n8\r\n        \r\n").await.unwrap();
    let error = tokio::time::timeout(std::time::Duration::from_secs(1), read)
        .await
        .expect("client waited for the final chunk")
        .unwrap()
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::DecodeFailed);
    assert!(error.message.contains("byte limit"));
}

#[tokio::test]
async fn dca_admission_uses_quote_coin_and_market_specific_notional_rules() {
    use sodex_sdk::trading::{
        advanced::{DcaSchedule, ScheduleKind},
        trader::{DcaParams, Side},
    };
    let (listener, client) = test_gateway(4096).await;
    for (market, quote_id) in [(Market::Perps, 0), (Market::Spot, 0), (Market::Spot, 1)] {
        let name = "BTC-USD";
        let mut row: Value = serde_json::from_str(include_str!("fixtures/symbol.json")).unwrap();
        row["quoteCoinID"] = json!(quote_id);
        row["quoteCoinPrecision"] = json!(2);
        row["minNotional"] = json!("20");
        row["maxNotional"] = json!("50");
        let route = format!("/api/v1/{}/markets/symbols", market.name());
        let (_, refresh) = tokio::join!(
            serve_routes(
                &listener,
                [(route.as_str(), json!({"code":0,"data":[row]}))]
            ),
            client.refresh_instruments(market)
        );
        refresh.unwrap();
        let instrument = client.instrument(market, name).await.unwrap();
        for (amount, valid) in [
            ("10", market == Market::Perps),
            ("100", market == Market::Perps),
            ("25", quote_id == 0),
            ("25.001", false),
            ("0", false),
            ("9.99", false),
        ] {
            let dca = DcaParams {
                side: Side::Buy,
                amount: Decimal::from_str_exact(amount).unwrap(),
                schedule: DcaSchedule {
                    kind: ScheduleKind::Daily,
                    hour: 1,
                    day: None,
                },
                min_price: None,
                max_price: None,
                randomize: false,
                immediate: true,
                expires_at: Some(1_800_000_000_000),
            };
            let prepared = dca.prepare(1, &instrument);
            assert_eq!(prepared.is_ok(), valid, "{market:?} {quote_id} {amount}");
            if let Ok(action) = prepared {
                let body: Value = serde_json::from_str(action.body()).unwrap();
                assert_eq!(body["expiresAt"], 1_800_000_000_000_u64);
            }
        }
    }
}
