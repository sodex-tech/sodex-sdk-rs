#[path = "../common/mod.rs"]
mod common;

use sodex_sdk::{
    Address,
    trading::{HistoryQuery, TradingClient},
};

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let owner: Address = common::arg(&mut std::env::args().skip(1), "owner address")?;
    let client = TradingClient::testnet()?;
    let accounts = client.subaccounts(owner).await?;
    println!(
        "owner={owner} primary account={} subaccounts={:?}",
        accounts.primary_account_id, accounts.subaccounts
    );
    let account = std::env::args()
        .nth(2)
        .map(|n| n.parse())
        .transpose()?
        .unwrap_or(accounts.primary_account_id);
    common::trading::verify_account(&accounts, account)?;
    let query = HistoryQuery {
        account_id: Some(account),
        ..Default::default()
    };
    println!(
        "spot balances={:?}",
        client.spot_balances(owner, &query).await?.balances
    );
    println!(
        "perps positions={:?}",
        client.perps_positions(owner, &query).await?
    );
    println!(
        "spot open orders={:?}",
        client.spot_open_orders(owner, &query).await?.orders
    );
    println!(
        "perps open orders={:?}",
        client.perps_open_orders(owner, &query).await?.orders
    );
    println!(
        "perps balances={:?}",
        client.perps_balances(owner, &query).await?.balances
    );
    for market in [sodex_sdk::Market::Spot, sodex_sdk::Market::Perps] {
        println!(
            "{} fee schedule={:?}",
            market.name(),
            client.account_fee_rate(market, owner, &query).await?
        );
    }
    println!(
        "Builder approval: approve_builder_fee check; actual fill fees: reconcile_builder_fees"
    );
    Ok(())
}
