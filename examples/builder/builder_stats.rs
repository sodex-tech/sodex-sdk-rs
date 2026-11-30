#[path = "../common/mod.rs"]
mod common;

use sodex_sdk::{Address, trading::TradingClient};

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let owner: Address = common::arg(&mut std::env::args().skip(1), "builder wallet")?;
    let client = TradingClient::mainnet()?;
    match client.builder_summary(owner, &[]).await? {
        Some(summary) => println!(
            "builderCode={} users={} trades={} volume={} earnings={}",
            summary.builder_code,
            summary.user_count,
            summary.trade_count,
            summary.trade_volume,
            summary.builder_fee
        ),
        None => println!("No summary for {owner}"),
    }
    for day in client.builder_daily_chart(owner, &[]).await? {
        println!(
            "{} users={} trades={} volume={} earnings={}",
            day.date, day.user_count, day.trade_count, day.trade_volume, day.builder_fee
        );
    }
    Ok(())
}
