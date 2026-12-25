use super::market::HistoryWindow;
use super::orders::MarketArg;
use super::{invalid, map_variants};

use clap::{Args, ValueEnum};
use serde_json::{Value, json};
use sodex_sdk::trading::{AccountQuery, HistoryQuery, TradingClient, UserQuery};
use sodex_sdk::{Address, Market, NetworkConfig, Result};

#[derive(Args)]
pub struct History {
    #[arg(long)]
    account_id: Option<u64>,
    #[arg(long)]
    symbol: Option<String>,
    /// Include TWAP child orders in order history and trades.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true)]
    include_twaps: Option<bool>,
    /// Include DCA child orders in order history and trades.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true)]
    include_dcas: Option<bool>,
    /// Include fund orders in Spot order history and trades.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true)]
    include_funds: Option<bool>,
    #[command(flatten)]
    window: HistoryWindow,
}

impl History {
    fn query(&self) -> HistoryQuery<'_> {
        HistoryQuery {
            account_id: self.account_id,
            symbol: self.symbol.as_deref(),
            include_twaps: self.include_twaps,
            include_dcas: self.include_dcas,
            include_funds: self.include_funds,
            ..self.window.query()
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub enum AccountData {
    State,
    Balances,
    Orders,
    OrderHistory,
    Trades,
    Positions,
    PositionHistory,
    FeeRate,
    Fundings,
    Liquidations,
    Twaps,
    TwapHistory,
    TwapTrades,
    Dcas,
    DcaHistory,
    DcaTrades,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum PublicData {
    Subaccounts,
    EvmBalances,
    Builders,
    BuilderSummary,
    BuilderDailyChart,
    RateLimit,
    FeeRate,
}

pub(super) async fn query(
    client: &TradingClient,
    market: Market,
    address: Address,
    kind: AccountData,
    history: &History,
) -> Result<Value> {
    let query = history.query();
    use AccountData::*;
    // The SDK projects each query to the wire fields the endpoint accepts.
    // Reject unsupported CLI flags so explicit filters cannot be silently dropped.
    let (symbol, limit, time_range, include_flags) = match kind {
        State | Balances | Positions => (false, false, false, false),
        Orders | FeeRate | Twaps | Dcas => (true, false, false, false),
        TwapHistory | TwapTrades | DcaHistory | DcaTrades | Liquidations => {
            (false, true, false, false)
        }
        PositionHistory | Fundings => (true, true, true, false),
        OrderHistory | Trades => (true, true, true, true),
    };
    let filters = [
        ("--symbol", query.symbol.is_some() && !symbol),
        ("--limit", query.limit.is_some() && !limit),
        ("--start-time", query.start_time.is_some() && !time_range),
        ("--end-time", query.end_time.is_some() && !time_range),
        (
            "--include-twaps",
            query.include_twaps.is_some() && !include_flags,
        ),
        (
            "--include-dcas",
            query.include_dcas.is_some() && !include_flags,
        ),
        (
            "--include-funds",
            query.include_funds.is_some() && !include_flags,
        ),
    ];
    if let Some((flag, _)) = filters.into_iter().find(|&(_, unsupported)| unsupported) {
        let name = kind.to_possible_value().expect("enum value");
        return Err(invalid(format!(
            "{} does not accept {flag}",
            name.get_name()
        )));
    }
    if market == Market::Perps && query.include_funds.is_some() {
        return Err(invalid("--include-funds is only supported for Spot"));
    }
    client
        .account_json(market, address, kind.into(), &query)
        .await
}

pub async fn public(
    config: NetworkConfig,
    address: Address,
    kind: PublicData,
    account_id: Option<u64>,
    limit: Option<u32>,
    market: Option<MarketArg>,
    symbol: Option<&str>,
) -> Result<Value> {
    if limit.is_some() && !matches!(kind, PublicData::BuilderDailyChart) {
        return Err(invalid("--limit is only supported for builder-daily-chart"));
    }
    if account_id.is_some()
        && !matches!(
            kind,
            PublicData::BuilderSummary | PublicData::BuilderDailyChart
        )
    {
        return Err(invalid(
            "--account-id is only supported for builder-summary and builder-daily-chart",
        ));
    }
    if limit.is_some_and(|n| !(1..=300).contains(&n)) {
        return Err(invalid(
            "builder-daily-chart --limit must be between 1 and 300",
        ));
    }
    let kind = match kind {
        PublicData::FeeRate => {
            let market = market.ok_or_else(|| invalid("fee-rate requires --market"))?;
            let rate = TradingClient::new(config)?
                .user_fee_rate(market.into(), address, symbol)
                .await?;
            return Ok(json!(rate));
        }
        PublicData::Subaccounts => UserQuery::Subaccounts,
        PublicData::EvmBalances => UserQuery::EvmBalances,
        PublicData::Builders => UserQuery::Builders,
        PublicData::BuilderSummary => UserQuery::BuilderSummary,
        PublicData::BuilderDailyChart => UserQuery::BuilderDailyChart,
        PublicData::RateLimit => UserQuery::RateLimit,
    };
    if market.is_some() {
        return Err(invalid("--market is only supported for fee-rate"));
    }
    if symbol.is_some() {
        return Err(invalid("--symbol is only supported for fee-rate"));
    }
    let account = account_id.map(|id| id.to_string());
    let limit = limit.map(|n| n.to_string());
    let mut query = Vec::new();
    if let Some(account) = account.as_deref() {
        query.push(("accountID", account));
    }
    if let Some(limit) = limit.as_deref() {
        query.push(("limit", limit));
    }
    TradingClient::new(config)?
        .user_json(address, kind, &query)
        .await
}

map_variants!(
    AccountData,
    AccountQuery,
    State,
    Balances,
    Orders,
    OrderHistory,
    Trades,
    Positions,
    PositionHistory,
    FeeRate,
    Fundings,
    Liquidations,
    Twaps,
    TwapHistory,
    TwapTrades,
    Dcas,
    DcaHistory,
    DcaTrades
);
