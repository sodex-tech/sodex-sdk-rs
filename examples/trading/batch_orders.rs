use sodex_sdk::{
    Address, ErrorKind,
    trading::{
        TradingClient,
        advanced::prepare_batch,
        trader::{Order, OrderRef, OrderStatus, Side},
    },
};

#[path = "../common/mod.rs"]
mod common;

use common::{
    arg,
    trading::{is_open, observe},
};

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let mut args = std::env::args().skip(1);
    let market = common::market(&mut args)?;
    let symbol: String = arg(&mut args, "symbol")?;
    let owner: Address = arg(&mut args, "owner")?;
    let account = arg(&mut args, "account ID")?;
    let first = common::decimal_arg(&mut args, "first price")?;
    let second = common::decimal_arg(&mut args, "second price")?;
    let quantity = common::decimal_arg(&mut args, "quantity per order")?;
    let options = common::WriteOptions::parse(args)?;
    let client = TradingClient::testnet()?;
    let instrument = client.instrument(market, &symbol).await?;
    let orders = [first, second].map(|price| Order::post_only(Side::Buy, price, quantity));
    let previews = orders
        .iter()
        .map(|o| o.prepare(account, &instrument))
        .collect::<sodex_sdk::Result<Vec<_>>>()?;
    let batch = prepare_batch(&previews)?;
    println!("{}", batch.preview());
    if !options.submit {
        return Ok(());
    }
    let signer = options.signer("SODEX_PRIVATE_KEY")?;
    if signer.address() != owner {
        return Err("use the owner's testnet wallet".into());
    }
    let trader = client.trader(account, &signer).market(market);
    let items = match trader
        .place_orders(orders.clone().map(|o| (&instrument, o)))
        .await
    {
        Ok(receipt) => {
            println!("batch status={:?}", receipt.status);
            receipt.items
        }
        Err(error) if error.kind == ErrorKind::SubmissionUnknown => {
            eprintln!("{error}; reconciling {}", batch.reference());
            Vec::new()
        }
        Err(error) => return Err(error.into()),
    };
    let mut cancellations = Vec::new();
    let mut unresolved = Vec::new();
    let mut rejected = Vec::new();
    for order in orders {
        let id = order.client_order_id.as_str();
        if let Some(item) = items.iter().find(|item| item.reference == id) {
            println!("{item:?}");
            if item.status == OrderStatus::Rejected {
                rejected.push(id.to_owned());
                continue;
            }
        }
        match observe(&trader, owner, &instrument, id, false).await {
            Ok(order) if is_open(&order) => cancellations.push(id.to_owned()),
            Ok(order) => println!("{id}: {order:?}"),
            Err(error) => {
                eprintln!("{error}");
                unresolved.push(id.to_owned());
            }
        }
    }
    if !cancellations.is_empty() {
        let targets = cancellations
            .iter()
            .map(|id| (&instrument, OrderRef::client_id(id)));
        let result = trader.cancel_orders(targets).await;
        println!("batch cancellation={result:?}");
        for id in cancellations {
            match observe(&trader, owner, &instrument, &id, true).await {
                Ok(order) => println!("{id}: {order:?}"),
                Err(error) => {
                    eprintln!("{error}");
                    unresolved.push(id);
                }
            }
        }
    }
    if !unresolved.is_empty() || !rejected.is_empty() {
        return Err(
            format!("rejected orders: {rejected:?}, unresolved orders: {unresolved:?}").into(),
        );
    }
    Ok(())
}
