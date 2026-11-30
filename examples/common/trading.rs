use super::Result;

use sodex_sdk::{
    Address,
    trading::{
        signing::Signer,
        trader::{AccountOrder, Instrument, MarketTrader, OrderLookup, OrderRef},
    },
};
use std::time::Duration;

pub async fn observe<S: Signer, M>(
    trader: &MarketTrader<'_, S, M>,
    owner: Address,
    symbol: &Instrument,
    reference: &str,
    terminal: bool,
) -> Result<AccountOrder> {
    let target = OrderRef::client_id(reference);
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let OrderLookup::Found(order) = trader.find_order(owner, symbol, &target).await?
                && (matches!(
                    order.common().status.as_str(),
                    "FILLED" | "CANCELED" | "EXPIRED" | "REJECTED" | "REPLACED"
                ) || (!terminal && is_open(&order)))
            {
                return Ok(*order);
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    })
    .await
    .map_err(|_| format!("order observation timed out; look up {reference} again"))?
}

pub fn is_open(order: &AccountOrder) -> bool {
    matches!(order.common().status.as_str(), "NEW" | "PARTIALLY_FILLED")
}

pub fn verify_account(
    accounts: &sodex_sdk::trading::read_types::UserSubaccounts,
    account: u64,
) -> Result {
    if account != accounts.primary_account_id
        && !accounts.subaccounts.iter().any(|s| s.id == account)
    {
        return Err("account does not belong to owner".into());
    }
    Ok(())
}
