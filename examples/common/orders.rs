use super::{Result, arg, market};
use sodex_sdk::{
    Address, Decimal, Market,
    trading::{
        HistoryQuery, TradingClient,
        read_types::{AccountTrade, SpotOrder},
        signing::OrderReference,
    },
};
use std::collections::{BTreeMap, BTreeSet};

pub struct AccountMarket {
    pub market: Market,
    pub symbol: String,
    pub owner: Address,
    pub account: u64,
}

impl AccountMarket {
    pub fn parse(args: &mut impl Iterator<Item = String>) -> Result<Self> {
        Ok(Self {
            market: market(args)?,
            symbol: arg(args, "symbol")?,
            owner: arg(args, "owner")?,
            account: arg(args, "account ID")?,
        })
    }
    pub fn query(&self) -> HistoryQuery<'_> {
        HistoryQuery {
            account_id: Some(self.account),
            symbol: Some(&self.symbol),
            limit: Some(100),
            ..Default::default()
        }
    }
}

pub fn reference(value: String) -> Result<OrderReference> {
    Ok(match value.strip_prefix("id:") {
        Some(n) => OrderReference::Id(n.parse()?),
        None => OrderReference::ClientId(value),
    })
}

fn matches(reference: &OrderReference, id: u64, client: &str) -> bool {
    match reference {
        OrderReference::Id(n) => *n == id,
        OrderReference::ClientId(s) => s == client,
    }
}

pub struct OrderReport {
    pub order: Option<SpotOrder>,
    pub fills: Vec<AccountTrade>,
}

impl OrderReport {
    pub fn filled(&self) -> Decimal {
        self.fills.iter().map(|f| f.quantity).sum()
    }
    pub fn complete(&self) -> bool {
        self.order
            .as_ref()
            .is_some_and(|o| o.executed_qty == self.filled())
    }
    pub fn fees_by_coin(&self) -> BTreeMap<&str, (Decimal, Decimal)> {
        let mut totals = BTreeMap::<&str, (Decimal, Decimal)>::new();
        for t in &self.fills {
            let entry = totals.entry(&t.fee_coin).or_default();
            entry.0 += t.fee;
            entry.1 += t.builder_fee.unwrap_or_default();
        }
        totals
    }
    pub fn print(&self) {
        if let Some(order) = &self.order {
            println!(
                "order={} status={} executed={} builder={:?}",
                order.order_id, order.status, order.executed_qty, order.builder
            );
        } else {
            println!("order not found in selected history window; outcome unknown");
        }
        for t in &self.fills {
            println!(
                "trade={} quantity={} price={} total_fee={} builder_fee={:?} coin={}",
                t.trade_id, t.quantity, t.price, t.fee, t.builder_fee, t.fee_coin
            );
        }
        println!(
            "observed fees by coin (total, included builder component)={:?}",
            self.fees_by_coin()
        );
        if !self.complete() {
            println!("history incomplete; supply a narrower or earlier time window");
        } else if self.fills.is_empty() {
            println!("no executions as of the order snapshot");
        }
    }
}

pub async fn report(
    client: &TradingClient,
    target: &AccountMarket,
    reference: &OrderReference,
    start: Option<u64>,
    end: Option<u64>,
) -> Result<OrderReport> {
    if start.zip(end).is_some_and(|(a, b)| a > b) {
        return Err("start exceeds end".into());
    }
    let query = target.query();
    let history = HistoryQuery {
        start_time: start,
        end_time: end,
        ..query.clone()
    };
    let orders = match target.market {
        Market::Spot => {
            let mut rows = client.spot_open_orders(target.owner, &query).await?.orders;
            rows.extend(client.spot_order_history(target.owner, &history).await?);
            rows
        }
        Market::Perps => {
            let mut rows = client.perps_open_orders(target.owner, &query).await?.orders;
            rows.extend(client.perps_order_history(target.owner, &history).await?);
            rows.into_iter().map(|o| o.spot_order).collect()
        }
    };
    let trades = client
        .account_trades(target.market, target.owner, &history)
        .await?;
    Ok(matching_rows(&target.symbol, reference, orders, trades))
}

pub fn matching_rows(
    symbol: &str,
    reference: &OrderReference,
    orders: Vec<SpotOrder>,
    trades: Vec<AccountTrade>,
) -> OrderReport {
    let order = orders
        .into_iter()
        .filter(|o| o.symbol == symbol && matches(reference, o.order_id, &o.client_order_id))
        .max_by_key(|o| o.updated_at);
    let exchange_id = order.as_ref().map(|row| OrderReference::Id(row.order_id));
    let fill_reference = exchange_id.as_ref().unwrap_or(reference);
    let mut seen = BTreeSet::new();
    let fills = trades
        .into_iter()
        .filter(|t| {
            t.symbol == symbol
                && matches(fill_reference, t.order_id, &t.client_order_id)
                && seen.insert(t.trade_id)
        })
        .collect();
    OrderReport { order, fills }
}

pub async fn reconcile(mut args: impl Iterator<Item = String>) -> Result {
    let mut args = args.by_ref().peekable();
    let client = if args.peek().is_some_and(|s| s == "--mainnet") {
        args.next();
        TradingClient::mainnet()?
    } else {
        TradingClient::testnet()?
    };
    println!("read network={}", client.config().network().name());
    let target = AccountMarket::parse(&mut args)?;
    let id = reference(arg(&mut args, "client ID or id:number")?)?;
    let start = args.next().map(|v| v.parse()).transpose()?;
    let end = args.next().map(|v| v.parse()).transpose()?;
    if args.next().is_some() {
        return Err("unexpected arguments".into());
    }
    report(&client, &target, &id, start, end).await?.print();
    Ok(())
}
