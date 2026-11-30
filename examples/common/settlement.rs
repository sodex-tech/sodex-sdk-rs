use super::Result;
use sodex_sdk::{
    Address, Decimal, Market,
    trading::{HistoryQuery, TradingClient},
};
use std::time::Duration;

pub async fn trading_balance(
    client: &TradingClient,
    market: Market,
    owner: Address,
    account: u64,
    coin: &str,
) -> Result<Decimal> {
    let query = HistoryQuery {
        account_id: Some(account),
        ..Default::default()
    };
    Ok(match market {
        Market::Spot => client
            .spot_balances(owner, &query)
            .await?
            .balances
            .into_iter()
            .find(|b| b.coin == coin)
            .map(|b| b.total),
        Market::Perps => client
            .perps_balances(owner, &query)
            .await?
            .balances
            .into_iter()
            .find(|b| b.coin == coin)
            .map(|b| b.total),
    }
    .unwrap_or_default())
}

pub async fn wait_for_trading_credit(
    client: &TradingClient,
    market: Market,
    owner: Address,
    account: u64,
    coin: &str,
    expected: Decimal,
) -> Result<Decimal> {
    tokio::time::timeout(Duration::from_secs(45), async {
        loop {
            let current = trading_balance(client, market, owner, account, coin).await?;
            if current >= expected {
                return Ok(current);
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    })
    .await
    .map_err(|_| "destination balance did not reach the expected amount")?
}
