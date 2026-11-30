#[path = "../common/mod.rs"]
mod common;

use sodex_sdk::{
    Address, B256, NetworkConfig, U256,
    evm::{
        EvmClient,
        vault::{DirectVaultAction, Vault},
    },
    wealth::{FundQuery, WealthClient},
};

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let mut args = std::env::args().skip(1);
    let fund: String = common::arg(&mut args, "fund ID")?;
    let owner: Address = common::arg(&mut args, "owner")?;
    let direction = args.next().ok_or("choose deposit or redeem")?;
    let raw: U256 = common::arg(&mut args, "amount in raw asset or share units")?;
    let config = NetworkConfig::default();
    let wealth = WealthClient::new(config.clone())?;
    let evm = EvmClient::new(config)?;
    evm.check_chain_id().await?;
    let vault = Vault::from_fund(&wealth.fund_json(&fund, FundQuery::Info, &[]).await?)?;
    let info = vault.info(&evm).await?;
    println!(
        "vault={} asset={} asset_decimals={} share_decimals={} allowance={}",
        vault.address,
        vault.asset,
        evm.decimals(vault.asset).await?,
        evm.decimals(vault.address).await?,
        evm.allowance(vault.asset, owner, vault.address).await?
    );
    println!(
        "minimum deposit={} minimum redeem={}",
        info.min_deposit, info.min_redeem_shares
    );
    println!(
        "owner asset balance={} share balance={}",
        evm.token_balance(vault.asset, owner).await?,
        vault.share_balance(&evm, owner).await?
    );
    let action = match direction.as_str() {
        "deposit" => DirectVaultAction::Deposit {
            assets: raw,
            receiver: owner,
            builder_fee: B256::ZERO,
            referral: B256::ZERO,
        },
        "redeem" => DirectVaultAction::Redeem {
            shares: raw,
            receiver: owner,
            builder_fee: B256::ZERO,
            referral: B256::ZERO,
        },
        _ => return Err("choose deposit or redeem".into()),
    };
    let call = vault.direct(owner, action)?;
    println!("{}", serde_json::to_string_pretty(&call)?);
    println!(
        "simulation={} gas_estimate={}",
        evm.call(&call).await?,
        evm.estimate_gas(&call).await?
    );
    Ok(())
}
