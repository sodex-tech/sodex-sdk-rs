use super::map_variants;
use super::market::HistoryWindow;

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
    #[command(flatten)]
    window: HistoryWindow,
}

impl History {
    fn query(&self) -> HistoryQuery<'_> {
        HistoryQuery {
            account_id: self.account_id,
            symbol: self.symbol.as_deref(),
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
    client
        .account_json(market, address, kind.into(), &history.query())
        .await
}

pub async fn public(config: NetworkConfig, address: Address, kind: PublicData) -> Result<Value> {
    TradingClient::new(config)?
        .user_json(address, kind.into(), &[])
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
