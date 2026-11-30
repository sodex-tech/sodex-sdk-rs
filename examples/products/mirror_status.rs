#[path = "../common/mod.rs"]
mod common;

use sodex_sdk::{
    NetworkConfig,
    mirror::{MirrorClient, WithdrawalReference},
};

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let mut args = std::env::args().skip(1);
    let asset: String = common::arg(&mut args, "asset")?;
    let chain: String = common::arg(&mut args, "external chain")?;
    let client = MirrorClient::new(NetworkConfig::default())?;
    let routes = client.asset_configs(Some(&asset)).await?;
    let matching: Vec<_> = routes
        .iter()
        .flat_map(|asset| asset.chains.iter())
        .filter(|route| route.chain_name == chain)
        .collect();
    if matching.is_empty() {
        return Err(format!("no route for {asset} on {chain}").into());
    }
    println!("{}", serde_json::to_string_pretty(&matching)?);
    let status = match args.next().as_deref() {
        None => None,
        Some("custody") => {
            let owner = common::arg(&mut args, "owner")?;
            let method = matching
                .iter()
                .filter_map(|r| r.custody.as_ref())
                .find(|m| m.allow_deposit)
                .ok_or("custody deposits unavailable")?;
            let address = client.chain_deposit_address(owner, &chain).await?;
            println!(
                "minimum={} address status={}",
                method.min_deposit_amount, address.status
            );
            if address.status.eq_ignore_ascii_case("enabled") {
                println!("custody destination={}", address.address);
            }
            None
        }
        Some("bridge") => {
            let method = matching
                .iter()
                .filter_map(|r| r.bridge.as_ref())
                .find(|m| m.allow_deposit)
                .ok_or("bridge deposits unavailable")?;
            println!(
                "minimum={} source-chain bridge contract={}",
                method.min_deposit_amount, method.bridge_address
            );
            None
        }
        Some("watch-deposit") => {
            let hash: String = common::arg(&mut args, "source tx hash")?;
            let seconds = args
                .next()
                .map(|s| s.parse::<u64>())
                .transpose()?
                .unwrap_or(30);
            let wait = async {
                loop {
                    let status = client.deposit_transfer_status(&chain, &hash).await?;
                    if !status.deposit_withdrawal_history.records.is_empty() {
                        return Ok::<_, sodex_sdk::Error>(status);
                    }
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                }
            };
            match tokio::time::timeout(std::time::Duration::from_secs(seconds), wait).await {
                Ok(result) => Some(result?),
                Err(_) => {
                    println!("not indexed within {seconds}s; resume with watch-deposit {hash}");
                    None
                }
            }
        }
        Some("deposit") => {
            let hash: String = common::arg(&mut args, "source transaction hash")?;
            Some(client.deposit_transfer_status(&chain, &hash).await?)
        }
        Some("withdraw-id") => {
            let id = common::arg(&mut args, "withdrawal ID")?;
            Some(
                client
                    .withdrawal_transfer_status(&chain, &WithdrawalReference::Id(id))
                    .await?,
            )
        }
        Some("withdraw-tx") => {
            let hash = common::arg(&mut args, "withdrawal transaction hash")?;
            Some(
                client
                    .withdrawal_transfer_status(&chain, &WithdrawalReference::Transaction(hash))
                    .await?,
            )
        }
        _ => return Err("choose deposit, withdraw-id, or withdraw-tx".into()),
    };
    if let Some(status) = status {
        println!("{}", serde_json::to_string_pretty(&status)?);
    }
    Ok(())
}
