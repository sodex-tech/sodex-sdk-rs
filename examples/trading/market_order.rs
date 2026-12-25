use sodex_sdk::{
    Decimal, ErrorKind,
    trading::{
        TradingClient,
        signing::{OrderKind, TimeInForce},
        trader::Order,
    },
};

#[path = "../common/mod.rs"]
mod common;

use common::{orders::AccountMarket, trading::observe};

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let mut args = std::env::args().skip(1);
    let target = AccountMarket::parse(&mut args)?;
    let side = common::side(&mut args)?;
    let kind = match args.next().as_deref() {
        Some("quantity") => OrderKind::MarketQuantity {
            quantity: common::decimal_arg(&mut args, "base quantity")?,
        },
        Some("funds") => OrderKind::MarketFunds {
            funds: common::decimal_arg(&mut args, "quote amount")?,
        },
        Some("ioc") => OrderKind::Limit {
            quantity: common::decimal_arg(&mut args, "base quantity")?,
            price: common::decimal_arg(&mut args, "limit price")?,
            time_in_force: TimeInForce::Ioc,
        },
        _ => return Err("choose quantity, funds, or ioc".into()),
    };
    let options = common::WriteOptions::parse(args)?;
    let client = TradingClient::testnet()?;
    let instrument = client.instrument(target.market, &target.symbol).await?;
    let request = Order::new(side, kind);
    let id = request.client_order_id.clone();
    println!(
        "{}",
        request.prepare(target.account, &instrument)?.preview()
    );
    if !options.submit {
        return Ok(());
    }
    let signer = options.owner(target.owner)?;
    println!("track {id}");
    let trader = client.trader(target.account, &signer).market(target.market);
    if let Err(e) = trader.place_order(&instrument, request).await {
        if e.kind != ErrorKind::SubmissionUnknown {
            return Err(e.into());
        }
        eprintln!("{e}");
    }
    let order = observe(&trader, target.owner, &instrument, &id, true).await?;
    let order = order.common();
    let avg = order.executed_value.checked_div(order.executed_qty);
    println!(
        "status={} filled={} average_price={avg:?}",
        order.status, order.executed_qty
    );
    match kind {
        OrderKind::MarketFunds { funds } | OrderKind::MarketFundsWithProtection { funds, .. } => {
            println!("unspent quote before fees={}", funds - order.executed_value)
        }
        OrderKind::MarketQuantity { quantity }
        | OrderKind::MarketQuantityWithProtection { quantity, .. }
        | OrderKind::Limit { quantity, .. } => println!(
            "unfilled base={}",
            (quantity - order.executed_qty).max(Decimal::ZERO)
        ),
    }
    Ok(())
}
