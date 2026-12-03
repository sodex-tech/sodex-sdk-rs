use sodex_sdk::{
    Address, ErrorKind,
    trading::{
        TradingClient,
        trader::{Order, OrderRef, OrderStatus, Replace, Side},
    },
};

#[path = "../common/mod.rs"]
mod common;

use common::{
    arg, millis,
    trading::{is_open, observe},
};

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let mut args = std::env::args().skip(1);
    if std::env::args().nth(1).as_deref() == Some("reconcile") {
        return common::orders::reconcile(args.skip(1)).await;
    }
    let market = common::market(&mut args)?;
    let symbol: String = arg(&mut args, "symbol")?;
    let owner: Address = arg(&mut args, "owner")?;
    let account = arg(&mut args, "account ID")?;
    let price = common::decimal_arg(&mut args, "limit price")?;
    let quantity = common::decimal_arg(&mut args, "quantity")?;
    let replacement_price = common::decimal_arg(&mut args, "replacement price")?;
    let options = common::WriteOptions::parse(args)?;
    let client = TradingClient::testnet()?;
    let instrument = client.instrument(market, &symbol).await?;
    let id = format!("order-example-{}", millis()?);
    let replacement = format!("{id}-replace");
    let order = Order::post_only(Side::Buy, price, quantity).client_id(&id);
    // Validate the replacement against this order's known size before placing it.
    Order::post_only(Side::Buy, replacement_price, quantity).prepare(account, &instrument)?;
    let changes = Replace::price(replacement_price).client_id(&replacement);
    println!(
        "place={} replace={}",
        order.prepare(account, &instrument)?.preview(),
        changes
            .prepare(account, &instrument, OrderRef::client_id(&id))?
            .preview()
    );
    if !options.submit {
        return Ok(());
    }
    let signer = options.signer("SODEX_PRIVATE_KEY")?;
    if signer.address() != owner {
        return Err("use the owner's testnet wallet".into());
    }
    let trader = client.trader(account, &signer).market(market);
    println!("track original {id} and replacement {replacement}");
    if let Err(error) = trader.place_order(&instrument, order).await {
        if error.kind != ErrorKind::SubmissionUnknown {
            return Err(error.into());
        }
        eprintln!("{error}; reconciling {id}");
    }
    let observed = observe(&trader, owner, &instrument, &id, false).await?;
    println!("original={observed:?}");
    if !is_open(&observed) {
        return Ok(());
    }
    let active = match trader
        .replace_order(&instrument, OrderRef::client_id(&id), changes)
        .await
    {
        Ok(receipt) if receipt.status == OrderStatus::Submitted => &replacement,
        Ok(receipt) if receipt.status == OrderStatus::Rejected => {
            eprintln!("{receipt:?}");
            &id
        }
        Err(error) if error.kind == ErrorKind::BusinessRejected => {
            eprintln!("{error}");
            &id
        }
        outcome => {
            eprintln!("{outcome:?}; reconciling replacement {replacement}");
            match observe(&trader, owner, &instrument, &replacement, false).await {
                Ok(order) if is_open(&order) => &replacement,
                Ok(order) => {
                    println!("replacement={order:?}");
                    return Ok(());
                }
                Err(error) => return Err(format!("{error}; also check original {id}").into()),
            }
        }
    };
    if is_open(&observe(&trader, owner, &instrument, active, false).await?) {
        let result = trader
            .cancel_order(&instrument, OrderRef::client_id(active))
            .await;
        println!("cancel={result:?}");
        println!(
            "final={:?}",
            observe(&trader, owner, &instrument, active, true).await?
        );
    }
    Ok(())
}
