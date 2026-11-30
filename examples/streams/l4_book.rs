#[path = "../common/mod.rs"]
mod common;

use sodex_sdk::{
    Decimal, Network, NetworkConfig,
    trading::{
        ws::{Channel, EventStream, Subscription, TypedEvent},
        ws_types::StreamData,
    },
};
use std::{collections::BTreeMap, time::Duration};

const DEPTH: usize = 10;

struct BookSide {
    levels: BTreeMap<Decimal, Decimal>,
    boundary: Option<Decimal>,
    bids: bool,
}

impl BookSide {
    fn snapshot(levels: Vec<(Decimal, Decimal)>, bids: bool) -> Self {
        let truncated = levels.len() >= DEPTH;
        let levels: BTreeMap<_, _> = levels.into_iter().collect();
        let worst = if bids {
            levels.first_key_value()
        } else {
            levels.last_key_value()
        };
        let boundary = worst.map(|(price, _)| *price).filter(|_| truncated);
        Self {
            levels,
            boundary,
            bids,
        }
    }

    fn update(&mut self, levels: Vec<(Decimal, Decimal)>) {
        for (price, size) in levels {
            // Prices past a truncated snapshot's edge cannot establish a best quote.
            if self.boundary.is_some_and(|edge| {
                if self.bids {
                    price < edge
                } else {
                    price > edge
                }
            }) {
                continue;
            }
            if size.is_zero() {
                self.levels.remove(&price);
            } else {
                self.levels.insert(price, size);
            }
        }
    }

    fn exhausted(&self) -> bool {
        self.levels.is_empty() && self.boundary.is_some()
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let mut args = std::env::args().skip(1);
    let market = common::market(&mut args)?;
    let symbol: String = common::arg(&mut args, "symbol")?;
    let subscription = Subscription::new(
        Channel::L4Book,
        serde_json::from_value(serde_json::json!({"symbol":symbol,"level":DEPTH}))?,
    )?;
    let config = NetworkConfig::new(Network::Testnet);
    let subscribe = || EventStream::subscribe(&config, market, subscription.clone());
    let mut stream = subscribe()?;
    let mut saw_snapshot = false;
    let run = async {
        let mut book = None;
        while let Some(event) = stream.next_typed().await? {
            match event {
                TypedEvent::Gap { .. }
                | TypedEvent::Disconnected { .. }
                | TypedEvent::Recovered => {
                    book = None;
                    println!("waiting for a fresh snapshot");
                    continue;
                }
                TypedEvent::Error { error } => return Err(error),
                TypedEvent::Data {
                    data: StreamData::DepthSnapshot(snapshot),
                    ..
                } => {
                    saw_snapshot = true;
                    let snapshot = snapshot.depth_snapshot;
                    book = Some((
                        BookSide::snapshot(snapshot.bids, true),
                        BookSide::snapshot(snapshot.asks, false),
                    ));
                }
                TypedEvent::Data {
                    data: StreamData::DepthUpdate(update),
                    ..
                } => {
                    if let Some((bids, asks)) = &mut book {
                        bids.update(update.depth_update.bids);
                        asks.update(update.depth_update.asks);
                        if bids.exhausted() || asks.exhausted() {
                            book = None;
                            // Replacing the stream cancels the old subscription on drop.
                            stream = subscribe()?;
                            println!("snapshot depth exhausted; refreshing book");
                            continue;
                        }
                    }
                }
                _ => continue,
            }
            if let Some((bids, asks)) = &book {
                println!(
                    "best bid={:?} best ask={:?}",
                    bids.levels.last_key_value(),
                    asks.levels.first_key_value()
                );
            }
        }
        Err(sodex_sdk::Error::new(
            sodex_sdk::ErrorKind::ConnectionFailed,
            "stream ended",
        ))
    };
    let result = tokio::time::timeout(Duration::from_secs(30), run).await;
    stream.close().await;
    if let Ok(result) = result {
        result?;
    }
    if !saw_snapshot {
        return Err("no L4 snapshot arrived before the deadline".into());
    }
    Ok(())
}

#[test]
fn exhausted_seed_requires_a_new_snapshot_on_either_side() {
    for bids in [true, false] {
        let seed: Vec<_> = (1..=DEPTH)
            .map(|i| (Decimal::from(i as u64), Decimal::ONE))
            .collect();
        let mut side = BookSide::snapshot(seed.clone(), bids);
        let outside = if bids {
            Decimal::ZERO
        } else {
            Decimal::from(11)
        };
        side.update(vec![(outside, Decimal::ONE)]);
        side.update(
            seed.iter()
                .skip(1)
                .map(|(p, _)| (*p, Decimal::ZERO))
                .collect(),
        );
        assert!(!side.exhausted());
        side.update(vec![(seed[0].0, Decimal::ZERO)]);
        assert!(side.exhausted());
        let mut fresh = BookSide::snapshot(vec![(outside, Decimal::ONE)], bids);
        assert_eq!(fresh.levels.get(&outside), Some(&Decimal::ONE));
        fresh.update(vec![(outside, Decimal::ZERO)]);
        assert!(!fresh.exhausted());
    }
}
