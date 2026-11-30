#[path = "../common/mod.rs"]
mod common;

use sodex_sdk::{NetworkConfig, wealth::WealthClient};

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let owner = common::arg(&mut std::env::args().skip(1), "owner")?;
    let client = WealthClient::new(NetworkConfig::default())?;
    let (positions, requests, pnl) = tokio::try_join!(
        client.positions(owner, &[]),
        client.in_flight(owner, &[]),
        client.pnl(owner, &[])
    )?;
    println!(
        "block={} held positions={} funds with in-flight data={}",
        positions.as_of_block,
        positions.positions.len(),
        requests.funds.len()
    );
    println!(
        "positions={}\nin_flight={}\npnl={}",
        serde_json::to_string_pretty(&positions)?,
        serde_json::to_string_pretty(&requests)?,
        serde_json::to_string_pretty(&pnl)?
    );
    Ok(())
}
