#[path = "../common/mod.rs"]
mod common;

use serde_json::{Value, json};
use sodex_sdk::trading::{account_types::SpotOrder, ws_types::UserTrade};
use sodex_sdk::{
    Address, Network, NetworkConfig,
    trading::{
        HistoryQuery, TradingClient,
        signing::OrderReference,
        ws::{Channel, EventStream, Subscription, TypedEvent},
        ws_types::StreamData,
    },
};
use std::{collections::HashSet, time::Duration};

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let mut args = std::env::args().skip(1);
    let market = common::market(&mut args)?;
    let owner: Address = common::arg(&mut args, "owner")?;
    let account: u64 = common::arg(&mut args, "account ID")?;
    let symbol: String = common::arg(&mut args, "symbol")?;
    let reference = args
        .next()
        .map(|id| {
            id.strip_prefix("id:")
                .map(|value| value.parse().map(OrderReference::Id))
                .unwrap_or_else(|| Ok(OrderReference::ClientId(id.clone())))
        })
        .transpose()?;
    let params = |channel| {
        Subscription::new(
            channel,
            serde_json::from_value(json!({"user":owner,"accountID":account,"symbols":[symbol]}))
                .expect("object"),
        )
    };
    let config = NetworkConfig::new(Network::Testnet);
    let client = TradingClient::testnet()?;
    let mut orders = EventStream::subscribe(&config, market, params(Channel::AccountOrderUpdate)?)?;
    let mut trades = EventStream::subscribe(&config, market, params(Channel::AccountTrade)?)?;
    let matches = |id: u64, client_id: &str| match &reference {
        Some(OrderReference::Id(expected)) => *expected == id,
        Some(OrderReference::ClientId(expected)) => expected == client_id,
        None => true,
    };
    let mut order_count = 0;
    let mut print_order = |order: &SpotOrder| {
        if order.symbol == symbol && matches(order.order_id, &order.client_order_id) {
            order_count += 1;
            println!(
                "order={} client={} status={}",
                order.order_id, order.client_order_id, order.status
            );
        }
    };
    let print_fill = |fill: &UserTrade, seen: &mut HashSet<u64>| {
        if fill.symbol == symbol
            && matches(fill.order_id, &fill.client_order_id)
            && seen.insert(fill.trade_id)
        {
            println!(
                "fill={} order={} client={} builder_fee={:?}",
                fill.trade_id, fill.order_id, fill.client_order_id, fill.builder_fee
            );
        }
    };
    let mut seen = HashSet::new();
    let mut acknowledged = [false; 2];
    let channels = ["accountOrderUpdate", "accountTrade"];
    let run = async {
        loop {
            let (index, event) = tokio::select! {
                event = orders.next_typed() => (0, event?),
                event = trades.next_typed() => (1, event?),
            };
            match event.ok_or("account stream ended")? {
                TypedEvent::Connected => {
                    acknowledged[index] = true;
                    println!("subscribed {}", channels[index]);
                }
                TypedEvent::Data { data, .. } => match data {
                    StreamData::SpotAccountOrders(updates) => {
                        for update in updates {
                            print_order(&update.spot_order_update.spot_order);
                        }
                    }
                    StreamData::PerpsAccountOrders(updates) => {
                        for update in updates {
                            print_order(&update.perps_order_update.perps_order.spot_order);
                        }
                    }
                    StreamData::SpotAccountTrades(trades) => {
                        for trade in trades {
                            print_fill(&trade.user_trade, &mut seen);
                        }
                    }
                    StreamData::PerpsAccountTrades(trades) => {
                        for trade in trades {
                            print_fill(&trade.user_perps_trade.user_trade, &mut seen);
                        }
                    }
                    _ => {}
                },
                TypedEvent::Recovered => {
                    println!("resubscribed {}", channels[index]);
                    let query = HistoryQuery {
                        account_id: Some(account),
                        symbol: Some(&symbol),
                        limit: Some(100),
                        ..Default::default()
                    };
                    if let Some(reference) = &reference {
                        let order = client
                            .find_order(market, owner, account, &symbol, reference)
                            .await?;
                        println!("reconciled order={}", order.unwrap_or(Value::Null));
                    }
                    for trade in client.account_trades(market, owner, &query).await? {
                        if trade.symbol == symbol
                            && matches(trade.order_id, &trade.client_order_id)
                            && seen.insert(trade.trade_id)
                        {
                            println!(
                                "reconciled fill order={} trade={}",
                                trade.order_id, trade.trade_id
                            );
                        }
                    }
                }
                TypedEvent::Disconnected { reason } => {
                    println!("{} disconnected: {reason}", channels[index])
                }
                TypedEvent::Error { error } => return Err(error.into()),
                _ => {}
            }
        }
    };
    let result: std::result::Result<common::Result, _> =
        tokio::time::timeout(Duration::from_secs(60), run).await;
    orders.close().await;
    trades.close().await;
    println!(
        "subscriptions={}/2 matching_order_updates={order_count} unique_fills={}",
        acknowledged.iter().filter(|ok| **ok).count(),
        seen.len()
    );
    if let Ok(result) = result {
        result?;
    }
    if !acknowledged.iter().all(|ok| *ok) {
        return Err("observation ended before both subscriptions were acknowledged".into());
    }
    Ok(())
}
