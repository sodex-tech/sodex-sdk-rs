use sodex_sdk::{
    ErrorKind, Market,
    trading::{
        TradingClient,
        signing::{OrderReference, StopOrder, StopType},
        trader::{AccountOrder, Order, OrderLookup, OrderStatus, Side},
    },
};

#[path = "../common/mod.rs"]
mod common;

use common::trading::observe;

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let mut args = std::env::args().skip(1);
    let symbol: String = common::arg(&mut args, "symbol")?;
    let owner = common::arg(&mut args, "owner")?;
    let account = common::arg(&mut args, "account")?;
    let price = common::decimal_arg(&mut args, "buy entry price")?;
    let qty = common::decimal_arg(&mut args, "quantity")?;
    let tp = common::decimal_arg(&mut args, "take profit trigger and limit")?;
    let sl = common::decimal_arg(&mut args, "stop loss market trigger")?;
    if !(sl < price && price < tp) {
        return Err("long bracket expects stop loss < entry < take profit".into());
    }
    let options = common::WriteOptions::parse(args)?;
    let client = TradingClient::testnet()?;
    let market = Market::Perps;
    let instrument = client.instrument(market, &symbol).await?;
    let id = format!("bracket-{}", common::millis()?);
    let stops = vec![
        StopOrder::limit(StopType::TakeProfit, tp, tp).client_id(format!("{id}-tp")),
        StopOrder::market(StopType::StopLoss, sl).client_id(format!("{id}-sl")),
    ];
    let entry = Order::post_only(Side::Buy, price, qty).client_id(&id);
    let action = entry.prepare_bracket(account, &instrument, stops.clone())?;
    println!("entry={id} TP={id}-tp SL={id}-sl {}", action.preview());
    if options.submit {
        let signer = options.owner(owner)?;
        let trader = client.trader(account, &signer).perps();
        match trader.place_bracket_order(&instrument, entry, stops).await {
            Ok(r) if r.status == OrderStatus::Rejected => {
                return Err(format!("bracket rejected: {:?}", r.items).into());
            }
            Ok(r) => println!("items={:?}", r.items),
            Err(e) if e.kind == ErrorKind::SubmissionUnknown => eprintln!("{e}"),
            Err(e) => return Err(e.into()),
        }
        let AccountOrder::Perps(parent) = observe(&trader, owner, &instrument, &id, false).await?
        else {
            return Err("expected a perpetual order".into());
        };
        println!(
            "parent={} attached IDs={:?}",
            parent.spot_order.status, parent.attached_order_ids
        );
        if parent.attached_order_ids.len() != 2 {
            return Err(
                "two attached orders not yet confirmed; reconcile all three client IDs".into(),
            );
        }
        for child in parent.attached_order_ids {
            let OrderLookup::Found(o) = trader
                .find_order(owner, &instrument, &OrderReference::Id(child))
                .await?
            else {
                return Err(format!("child {child} not observed").into());
            };
            println!("child {child}: {}", o.common().status);
        }
    }
    Ok(())
}
