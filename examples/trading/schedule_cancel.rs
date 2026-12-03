use sodex_sdk::{
    Market, Network,
    trading::{
        TradingClient,
        advanced::{AdvancedAction, ScheduleCancel},
        trader::{Order, OrderRef, Side},
    },
};
use std::time::Duration;

#[path = "../common/mod.rs"]
mod common;

use common::{orders::AccountMarket, trading::observe};

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let mut args = std::env::args().skip(1);
    let t = AccountMarket::parse(&mut args)?;
    let price = common::decimal_arg(&mut args, "resting buy price")?;
    let quantity = common::decimal_arg(&mut args, "quantity")?;
    let options = common::WriteOptions::parse(args)?;
    let client = TradingClient::testnet()?;
    let instrument = client.instrument(t.market, &t.symbol).await?;
    let id = format!("timer-{}", common::millis()?);
    let order = Order::post_only(Side::Buy, price, quantity).client_id(&id);
    let timer = |time| {
        AdvancedAction::ScheduleCancel(ScheduleCancel {
            account_id: t.account,
            scheduled_timestamp: time,
        })
        .prepare(Network::Testnet, t.market)
    };
    println!(
        "market={} account={} scope=ALL open orders across symbols; use a dedicated account; daily limit 10 triggers",
        t.market.name(),
        t.account
    );
    println!(
        "order={} timer={} disarm={}",
        order.prepare(t.account, &instrument)?.preview(),
        timer(Some(common::millis()? + 10000))?.preview(),
        timer(None)?.preview()
    );
    if !options.submit {
        return Ok(());
    }
    let signer = options.owner(t.owner)?;
    let trader = client.trader(t.account, &signer).market(t.market);
    let all = sodex_sdk::trading::HistoryQuery {
        account_id: Some(t.account),
        ..Default::default()
    };
    let count = match t.market {
        Market::Spot => client.spot_open_orders(t.owner, &all).await?.orders.len(),
        Market::Perps => client.perps_open_orders(t.owner, &all).await?.orders.len(),
    };
    if count != 0 {
        return Err("use an empty dedicated account for this account-wide timer".into());
    }
    println!("track order {id}");
    let run = async {
        trader.place_order(&instrument, order).await?;
        let check_resting = || async {
            let row = observe(&trader, t.owner, &instrument, &id, false).await?;
            if !common::trading::is_open(&row) {
                return Err("example order did not rest".into());
            }
            Ok::<_, Box<dyn std::error::Error>>(())
        };
        check_resting().await?;
        trader.schedule_cancel_at(common::millis()? + 10000).await?;
        let renewed = common::millis()? + 14000;
        trader.schedule_cancel_at(renewed).await?;
        trader.clear_scheduled_cancel().await?;
        tokio::time::sleep(Duration::from_millis(
            (renewed + 1000).saturating_sub(common::millis()?),
        ))
        .await;
        check_resting().await?;
        println!("order survived disarmed deadline");
        trader.schedule_cancel_at(common::millis()? + 10000).await?;
        let row = observe(&trader, t.owner, &instrument, &id, true).await?;
        println!("after stopping renewal: {}", row.common().status);
        if row.common().status != "CANCELED" {
            return Err("expected cancellation".into());
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    }
    .await;
    if run.is_err() {
        eprintln!("disarm result={:?}", trader.clear_scheduled_cancel().await);
        eprintln!(
            "cleanup {id}: {:?}",
            trader
                .cancel_order(&instrument, OrderRef::client_id(&id))
                .await
        );
    }
    run
}
