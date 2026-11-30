#[path = "../common/mod.rs"]
mod common;

use sodex_sdk::{
    Market, Network, NetworkConfig,
    trading::{
        HistoryQuery, TradingClient,
        read_types::Candle,
        ws::{Channel, EventStream, Subscription, TypedEvent},
        ws_types::StreamData,
    },
};
use std::{collections::BTreeMap, time::Duration};

const MINUTE: u64 = 60_000;
type Bars = BTreeMap<u64, Candle>;

async fn backfill(
    client: &TradingClient,
    market: Market,
    symbol: &str,
    bars: &mut Bars,
    until: u64,
) -> common::Result {
    // Fetch closed minutes only. Re-fetch the last local bar, which could have
    // been provisional when the socket disconnected.
    let mut start = bars
        .last_key_value()
        .map(|(t, _)| *t)
        .unwrap_or_else(|| until.saturating_sub(10 * MINUTE));
    while start < until {
        let end = (start + 100 * MINUTE).min(until);
        let query = HistoryQuery {
            start_time: Some(start),
            end_time: Some(end - 1),
            limit: Some(100),
            ..Default::default()
        };
        merge_closed(
            bars,
            client.market_candles(market, symbol, "1m", &query).await?,
            start..end,
        );
        start = end;
    }
    Ok(())
}

fn merge_closed(bars: &mut Bars, history: Vec<Candle>, window: std::ops::Range<u64>) {
    for bar in history {
        if window.contains(&bar.start_timestamp) {
            bars.insert(bar.start_timestamp, bar);
        }
    }
}

fn apply(bars: &mut Bars, c: sodex_sdk::trading::ws_types::Candle) {
    bars.insert(
        c.start_timestamp,
        Candle {
            start_timestamp: c.start_timestamp,
            open_price: c.open_price,
            high_price: c.high_price,
            low_price: c.low_price,
            close_price: c.close_price,
            base_volume: c.base_volume,
            quote_volume: c.quote_volume,
            trades: Some(c.trades),
        },
    );
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let mut args = std::env::args().skip(1);
    let market = common::market(&mut args)?;
    let symbol: String = common::arg(&mut args, "symbol")?;
    let client = TradingClient::testnet()?;
    let sub = Subscription::new(
        Channel::Candle,
        serde_json::from_value(serde_json::json!({"symbol":symbol,"interval":"1m"}))?,
    )?;
    let mut stream = EventStream::subscribe(&NetworkConfig::new(Network::Testnet), market, sub)?;
    let run = async {
        let mut bars = Bars::new();
        let mut refresh = true;
        let mut updates = 0;
        while let Some(event) = stream.next_typed().await? {
            match event {
                TypedEvent::Recovered | TypedEvent::Gap { .. } => refresh = true,
                TypedEvent::Data {
                    data: StreamData::Candle(c),
                    ..
                } if c.symbol == symbol && c.interval == "1m" => {
                    let t = c.start_timestamp;
                    if bars.last_key_value().is_some_and(|(last, _)| t < *last) {
                        continue;
                    }
                    if refresh
                        || bars
                            .last_key_value()
                            .is_some_and(|(last, _)| t > *last + MINUTE)
                    {
                        backfill(&client, market, &symbol, &mut bars, t).await?;
                        refresh = false;
                    }
                    apply(&mut bars, c);
                    updates += 1;
                    println!(
                        "{symbol} 1m bars={} latest={:?}",
                        bars.len(),
                        bars.last_key_value()
                    );
                    if updates == 3 {
                        return Ok::<_, Box<dyn std::error::Error>>(());
                    }
                }
                TypedEvent::Error { error } => return Err(error.into()),
                _ => {}
            }
        }
        Err("stream ended".into())
    };
    let result = tokio::time::timeout(Duration::from_secs(45), run).await;
    stream.close().await;
    result??;
    Ok(())
}

#[test]
fn replay_overlap_and_gap() {
    fn bar(t: u64, c: u32) -> sodex_sdk::trading::ws_types::Candle {
        serde_json::from_value(serde_json::json!({"s":"BTC-USD","i":"1m","t":t,"T":t+1000,"o":"1","h":"5","l":"1","c":c.to_string(),"v":"1","q":"2","n":1,"x":false})).unwrap()
    }
    let mut bars = Bars::new();
    apply(&mut bars, bar(0, 1));
    apply(&mut bars, bar(0, 2));
    apply(&mut bars, bar(0, 3));
    assert_eq!(bars.len(), 1);
    assert_eq!(bars[&0].close_price, 3.into());
    let historical = |t, c| Candle {
        start_timestamp: t,
        open_price: 1.into(),
        high_price: 5.into(),
        low_price: 1.into(),
        close_price: sodex_sdk::Decimal::from(c),
        base_volume: 1.into(),
        quote_volume: 2.into(),
        trades: Some(1),
    };
    // On reconnect REST corrects the last provisional bar and supplies a missing minute.
    merge_closed(
        &mut bars,
        vec![
            historical(0, 4u32),
            historical(MINUTE, 4),
            historical(2 * MINUTE, 1),
        ],
        0..2 * MINUTE,
    );
    assert_eq!(bars[&0].close_price, 4.into());
    assert!(!bars.contains_key(&(2 * MINUTE)));
    apply(&mut bars, bar(2 * MINUTE, 5));
    assert_eq!(
        bars.keys().copied().collect::<Vec<_>>(),
        [0, MINUTE, 2 * MINUTE]
    );
}
