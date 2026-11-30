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
    Address, ErrorKind, Market, Network, NetworkConfig,
    trading::{
        HistoryQuery, TradingClient,
        trader::{MarketData, OrderLookup, OrderRef},
    },
};
use std::convert::Infallible;
use tokio::net::TcpListener;

async fn serve_routes<'a>(
    listener: TcpListener,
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
            let body = Full::new(Bytes::from(response.to_string()));
            async { Ok::<_, Infallible>(Response::new(body)) }
        });
        hyper::server::conn::http1::Builder::new()
            .keep_alive(false)
            .serve_connection(TokioIo::new(socket), handler)
            .await
            .unwrap();
    }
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
    let routes = [
        ("/api/v1/spot/markets/symbols", spot.clone()),
        ("/api/v1/perps/markets/symbols", perps.clone()),
        (
            "/api/v1/perps/markets/tickers?symbol=BTC-USD",
            data("perps-ticker"),
        ),
        (
            "/api/v1/perps/markets/BTC-USD/klines?interval=1m",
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
    let gateway = serve_routes(listener, routes);
    let consumer = async {
        let symbol = "BTC-USD";
        assert_eq!(
            client.spot_symbols().await.unwrap()[0].base_coin_id,
            spot["data"][0]["baseCoinID"].as_u64().unwrap()
        );
        assert_eq!(
            u64::from(client.perps_symbols().await.unwrap()[0].max_leverage),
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
                .market_candles(Market::Perps, symbol, "1m", &HistoryQuery::default())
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
        let history = format!("{orders}/history?accountID=42&symbol={canonical}&limit=500");
        let data = |payload: Value| json!({"code":0, "data":payload});
        let snapshot = |rows: Value| data(json!({"blockHeight":1, "blockTime":2, "orders":rows}));
        let order = json!({"symbol":canonical,"orderID":101,"clOrdID":"maker","side":"BUY",
            "type":"LIMIT","timeInForce":"GTC","status":"NEW","executedQty":"0",
            "executedValue":"0","marginFrozen":"0","createdAt":1,"updatedAt":2,
            "positionSide":"BOTH","reduceOnly":false});
        let mut malformed = order.clone();
        malformed["orderID"] = json!("102");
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
            client.refresh_instruments(market).await.unwrap();
            let absent = trader.find_order(owner, &name, &id).await.unwrap_err();
            assert_eq!(absent.kind, ErrorKind::InvalidInput);
            let stale = trader.find_order(owner, &handle, &id).await.unwrap_err();
            assert_eq!(stale.kind, ErrorKind::BusinessRejected);
        };
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            tokio::join!(serve_routes(listener, routes), consumer);
        })
        .await
        .unwrap();
    }
}
