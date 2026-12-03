use sodex_sdk::{
    Address, ErrorKind, Market,
    trading::{
        HistoryQuery, TradingClient,
        trader::{Order, OrderBuilder},
    },
};

#[path = "../common/mod.rs"]
mod common;

use common::{arg, millis, trading::observe};

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let mut args = std::env::args().skip(1);
    let market = common::market(&mut args)?;
    let symbol: String = arg(&mut args, "symbol")?;
    let owner: Address = arg(&mut args, "owner")?;
    let account = arg(&mut args, "account ID")?;
    let price = common::decimal_arg(&mut args, "limit price")?;
    let quantity = common::decimal_arg(&mut args, "quantity")?;
    let builder = OrderBuilder {
        id: arg(&mut args, "builder account ID")?,
        fee: arg(&mut args, "order fee in tenths of a bp")?,
    };
    let mut args = args.peekable();
    let side = match args.peek().map(String::as_str) {
        Some("buy" | "sell") => common::side(&mut args)?,
        _ => sodex_sdk::trading::signing::Side::Buy,
    };
    let eligible = fee_eligible(market, side);
    println!("side={side:?} eligible to charge Builder fee={eligible}");
    let options = common::WriteOptions::parse(args)?;
    let client = TradingClient::testnet()?;
    let approved = client.builders(owner).await?;
    let approvals = match market {
        Market::Spot => approved.spot,
        Market::Perps => approved.perps,
    };
    let cap = approvals
        .iter()
        .find(|approval| approval.builder_id == builder.id)
        .map(|approval| approval.fee_rate);
    let market_cap = match market {
        Market::Spot => 2000,
        Market::Perps => 200,
    };
    println!("market cap={market_cap} tenths of a basis point");
    let instrument = client.instrument(market, &symbol).await?;
    let id = format!("builder-order-{}", millis()?);
    let order = Order::post_only(side, price, quantity)
        .client_id(&id)
        .with_builder(builder);
    println!(
        "approved maximum={cap:?} requested={} (tenths of a bp)\n{}",
        builder.fee,
        order.prepare(account, &instrument)?.preview()
    );
    if !options.submit {
        return Ok(());
    }
    if cap.is_none_or(|cap| builder.fee > cap) || builder.fee > market_cap {
        return Err("example requires an approved rate within both caps; protocol fees may be reduced or zero".into());
    }
    let signer = options.signer("SODEX_PRIVATE_KEY")?;
    let key = std::env::var("SODEX_API_KEY_NAME").ok();
    if key.is_none() && signer.address() != owner {
        return Err("provide the owner's signer or a registered API key name".into());
    }
    println!("track client order {id}");
    let trader = match key.as_deref() {
        Some(name) => client.trader_with_api_key(account, &signer, name),
        None => client.trader(account, &signer),
    };
    let trader = trader.market(market);
    if let Err(error) = trader.place_order(&instrument, order).await {
        if error.kind != ErrorKind::SubmissionUnknown {
            return Err(error.into());
        }
        eprintln!("{error}; reconciling {id}");
    }
    let order = observe(&trader, owner, &instrument, &id, false).await?;
    let order = order.common();
    println!("order={} builder={:?}", order.order_id, order.builder);
    if order.builder.as_ref().map(|entry| entry.builder_id) != Some(builder.id) {
        return Err(format!("order {id} did not report the requested Builder ID").into());
    }
    let query = HistoryQuery {
        account_id: Some(account),
        symbol: Some(&symbol),
        limit: Some(100),
        ..Default::default()
    };
    let mut count = 0;
    for trade in trader
        .trades(owner, query)
        .await?
        .into_iter()
        .filter(|trade| trade.client_order_id == id)
    {
        count += 1;
        println!(
            "trade={} builder fee={:?} {}",
            trade.trade_id, trade.builder_fee, trade.fee_coin
        );
    }
    if count == 0 {
        println!(
            "No matching fill yet. Continue with cargo run --example account_events -- {} {owner} {account} {symbol} {id}",
            market.name()
        );
    }
    Ok(())
}

fn fee_eligible(market: Market, side: sodex_sdk::trading::signing::Side) -> bool {
    market == Market::Perps || side == sodex_sdk::trading::signing::Side::Sell
}

#[test]
fn chargeable_sides() {
    use sodex_sdk::trading::signing::Side::{Buy, Sell};
    for (m, s, fee) in [
        (Market::Spot, Buy, None),
        (Market::Spot, Sell, Some("0.01")),
        (Market::Perps, Buy, Some("0.01")),
        (Market::Perps, Sell, Some("0.01")),
    ] {
        let fill:sodex_sdk::trading::read_types::AccountTrade=serde_json::from_value(serde_json::json!({"symbol":"TEST","tradeID":1,"orderID":2,"clOrdID":"order","side":s,"price":"100","quantity":"1","fee":"0.1","builderFee":fee,"feeCoin":"USD","time":1,"isMaker":true})).unwrap();
        assert_eq!(
            fee_eligible(m, s),
            fill.builder_fee.unwrap_or_default() > sodex_sdk::Decimal::ZERO
        );
    }
}
