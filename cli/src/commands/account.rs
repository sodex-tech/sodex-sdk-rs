use super::market::HistoryWindow;
use super::{invalid, map_variants};

use clap::{Args, ValueEnum};
use serde_json::Value;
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
    if matches!(
        kind,
        TwapHistory | TwapTrades | DcaHistory | DcaTrades | Positions | Liquidations
    ) {
        let name = kind.to_possible_value().expect("enum value");
        if query.symbol.is_some()
            || query.start_time.is_some()
            || query.end_time.is_some()
            || query.include_twaps.is_some()
            || query.include_dcas.is_some()
            || query.include_funds.is_some()
        {
            return Err(invalid(format!(
                "{} does not accept --symbol, --start-time, --end-time or --include-* filters",
                name.get_name()
            )));
        }
        if matches!(kind, Positions) && query.limit.is_some() {
            return Err(invalid("positions does not accept --limit"));
        }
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
        .user_json(address, kind.into(), &query)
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

map_variants!(
    PublicData,
    UserQuery,
    Subaccounts,
    EvmBalances,
    Builders,
    BuilderSummary,
    BuilderDailyChart,
    RateLimit
);
