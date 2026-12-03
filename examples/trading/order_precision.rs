use sodex_sdk::{
    Decimal,
    trading::{
        TradingClient,
        trader::{Order, Side},
    },
};

#[path = "../common/mod.rs"]
mod common;

fn align(value: Decimal, increment: Decimal, up: bool) -> common::Result<Decimal> {
    if value <= Decimal::ZERO || increment <= Decimal::ZERO {
        return Err("values and increments must be positive".into());
    }
    let rem = value.checked_rem(increment).ok_or("decimal range")?;
    let floor = value - rem;
    if up && !rem.is_zero() {
        Ok(floor.checked_add(increment).ok_or("decimal overflow")?)
    } else {
        Ok(floor)
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let mut args = std::env::args().skip(1);
    let market = common::market(&mut args)?;
    let symbol: String = common::arg(&mut args, "symbol")?;
    let side = common::side(&mut args)?;
    let price = common::decimal_arg(&mut args, "price boundary")?;
    let quantity = common::decimal_arg(&mut args, "quantity")?;
    let metadata = TradingClient::testnet()?
        .instrument(market, &symbol)
        .await?;
    let rules = metadata.symbol();
    let px = align(price, rules.tick_size, matches!(side, Side::Sell))?;
    let qty = align(quantity, rules.step_size, false)?;
    println!(
        "tick={} step={} minimum_notional={} price {price} -> {px} (delta {}), quantity {quantity} -> {qty} (delta {})",
        rules.tick_size,
        rules.step_size,
        rules.min_notional,
        px - price,
        qty - quantity
    );
    let order = Order::post_only(side, px, qty).client_id("precision-preview");
    println!("{}", order.prepare(1, &metadata)?.preview());
    Ok(())
}

#[test]
fn non_power_of_ten_tick_preserves_price_bound() {
    let tick = Decimal::new(5, 2);
    let px = Decimal::new(102, 2);
    assert_eq!(align(px, tick, false).unwrap(), Decimal::ONE);
    assert_eq!(align(px, tick, true).unwrap(), Decimal::new(105, 2));
    let symbol: sodex_sdk::trading::types::Symbol =
        serde_json::from_str(include_str!("../../tests/fixtures/symbol.json")).unwrap();
    let qty = align(Decimal::new(50999, 6), Decimal::new(1, 2), false).unwrap();
    assert!(
        sodex_sdk::trading::signing::OrderRequest {
            account_id: 1,
            client_order_id: "test".into(),
            side: Side::Buy,
            reduce_only: false,
            order: sodex_sdk::trading::signing::OrderKind::Limit {
                price: 99.into(),
                quantity: qty,
                time_in_force: sodex_sdk::trading::signing::TimeInForce::PostOnly
            }
        }
        .prepare(
            sodex_sdk::Network::Testnet,
            sodex_sdk::Market::Perps,
            &symbol
        )
        .is_err()
    );
}

#[test]
fn decimal_arguments_require_exact_plain_decimals() {
    let parse = |s: &str| common::decimal_arg(&mut [s.to_owned()].into_iter(), "price");
    assert_eq!(parse(" 1.50 ").unwrap(), Decimal::new(150, 2));
    assert!(parse("1e2").is_err());
    assert!(parse("1.00000000000000000000000000001").is_err());
}
