#[path = "../common/mod.rs"]
mod common;

use sodex_sdk::trading::{HistoryQuery, TradingClient};

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let mut args = std::env::args().skip(1);
    let symbol: String = common::arg(&mut args, "symbol")?;
    let owner = common::arg(&mut args, "owner")?;
    let account = common::arg(&mut args, "account")?;
    let client = TradingClient::testnet()?;
    common::trading::verify_account(&client.subaccounts(owner).await?, account)?;
    let market = client
        .perps_symbols(None)
        .await?
        .into_iter()
        .find(|m| m.rules.name == symbol)
        .ok_or("unknown symbol")?;
    println!(
        "{} max leverage={} default={} tiers={:#?}",
        symbol, market.max_leverage, market.init_leverage, market.margin_tiers
    );
    let state = client
        .perps_account_state(
            owner,
            &HistoryQuery {
                account_id: Some(account),
                ..Default::default()
            },
        )
        .await?;
    println!(
        "account={} available margin={} configured={:?}",
        account,
        state.available_margin,
        state.symbol_configs.iter().find(|s| s.symbol == symbol)
    );
    let positions: Vec<_> = state
        .positions
        .iter()
        .filter(|p| p.symbol == symbol)
        .collect();
    println!("positions={positions:#?}");
    Ok(())
}
