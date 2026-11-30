use serde_json::json;
use sodex_sdk::trading::types::{OrderBook, Symbol};
use std::{cmp::Reverse, fmt::Write as _};

pub(super) fn markets_table(markets: &[Symbol]) -> String {
    if markets.is_empty() {
        return "No markets returned.\n".into();
    }
    let mut table = String::new();
    for market in markets {
        writeln!(
            table,
            "{} ({}) · {} · ID {} · base {} · quote {}",
            market.name,
            market.display_name,
            market.status,
            market.id,
            market.base_coin,
            market.quote_coin,
        )
        .unwrap();
        writeln!(
            table,
            "  Price: min {}, max {}, tick {}    Quantity: min {}, max {}, step {}",
            market.min_price,
            upper_limit(market.max_price),
            market.tick_size,
            market.min_quantity,
            upper_limit(market.max_quantity),
            market.step_size,
        )
        .unwrap();
        writeln!(
            table,
            "  Market quantity: min {}, max {}    Notional: min {}, max {}",
            market.market_min_quantity,
            upper_limit(market.market_max_quantity),
            market.min_notional,
            upper_limit(market.max_notional),
        )
        .unwrap();
        let properties = serde_json::to_value(market).expect("symbol is serializable");
        for (label, keys) in [
            (
                "Asset IDs and precision",
                &[
                    "baseCoinID",
                    "quoteCoinID",
                    "baseCoinPrecision",
                    "quoteCoinPrecision",
                    "pricePrecision",
                    "quantityPrecision",
                ][..],
            ),
            (
                "Price protections",
                &[
                    "buyLimitUpRatio",
                    "sellLimitDownRatio",
                    "marketDeviationRatio",
                ][..],
            ),
            ("Fees", &["makerFee", "takerFee", "feeDiscount"][..]),
            (
                "Leverage and open interest",
                &[
                    "initLeverage",
                    "maxLeverage",
                    "openInterestCap",
                    "openInterestCapUSD",
                ][..],
            ),
            (
                "Funding",
                &[
                    "fundingInterval",
                    "interestRate",
                    "minFundingRate",
                    "maxFundingRate",
                    "fundingDiscount",
                ][..],
            ),
        ] {
            let fields: Vec<_> = keys
                .iter()
                .filter_map(|&key| {
                    let value = properties.get(key)?;
                    let text = value
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| value.to_string());
                    let key = if key == "fundingInterval" {
                        "fundingInterval (s)"
                    } else {
                        key
                    };
                    Some(format!("{key}={text}"))
                })
                .collect();
            if !fields.is_empty() {
                writeln!(table, "  {label}: {}", fields.join(" · ")).unwrap();
            }
        }
        if let Some(tiers) = &market.margin_tiers {
            writeln!(table, "  Margin tiers: {}", tiers.len()).unwrap();
            for tier in tiers {
                writeln!(
                    table,
                    "    Notional ≤ {} · leverage {}x · maintenance rate {} · deduction {}",
                    tier.max_notional_value,
                    tier.max_leverage,
                    tier.maintenance_margin_rate,
                    tier.maintenance_deduction
                )
                .unwrap();
                if !tier.extra.is_empty() {
                    writeln!(table, "    Additional tier fields: {}", json!(&tier.extra)).unwrap();
                }
            }
        }
        if !market.extra.is_empty() {
            writeln!(table, "  Additional fields: {}", json!(&market.extra)).unwrap();
        }
    }
    table
}

fn upper_limit(value: sodex_sdk::Decimal) -> String {
    if value > sodex_sdk::Decimal::ZERO {
        value.to_string()
    } else {
        "unbounded".into()
    }
}

pub(super) fn book_table(symbol: &str, mut book: OrderBook) -> String {
    book.bids.sort_by_key(|(price, _)| Reverse(*price));
    book.asks.sort_by_key(|(price, _)| *price);

    let mut table = format!("{symbol} · book update {}\n", book.update_id);
    writeln!(
        table,
        "Block height: {} · block time (Unix ms): {}",
        book.block_height, book.block_time
    )
    .unwrap();
    writeln!(table, "{:<6} {:>20} {:>20}", "SIDE", "PRICE", "SIZE").unwrap();
    for (side, levels) in [("BID", book.bids), ("ASK", book.asks)] {
        if levels.is_empty() {
            writeln!(table, "{side:<6} {:>20} {:>20}", "-", "-").unwrap();
        }
        for (price, size) in levels {
            writeln!(table, "{side:<6} {price:>20} {size:>20}").unwrap();
        }
    }
    table
}

#[cfg(test)]
#[test]
fn book_table_shows_depth_best_first_and_marks_an_empty_side() {
    let book: OrderBook = serde_json::from_value(serde_json::json!({
        "blockTime": 1733340012345_u64, "blockHeight": 88, "updateID": 42,
        "bids": [["98", "2"], ["100", "1"]],
        "asks": [["103", "3"], ["101", "4"]]
    }))
    .unwrap();

    let table = book_table("BTC-USD", book.clone());
    assert!(table.starts_with("BTC-USD · book update 42\n"));
    assert!(table.contains("Block height: 88 · block time (Unix ms): 1733340012345\n"));
    assert_eq!(
        table
            .lines()
            .skip(3)
            .flat_map(str::split_whitespace)
            .collect::<Vec<_>>(),
        [
            "BID", "100", "1", "BID", "98", "2", "ASK", "101", "4", "ASK", "103", "3"
        ]
    );

    let table = book_table(
        "BTC-USD",
        OrderBook {
            asks: vec![],
            ..book
        },
    );
    assert!(
        table
            .split_whitespace()
            .collect::<Vec<_>>()
            .ends_with(&["ASK", "-", "-"])
    );
}
