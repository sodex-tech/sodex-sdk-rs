#[path = "../common/mod.rs"]
mod common;

use sodex_sdk::{
    Address, Network, NetworkConfig, U256,
    evm::{AlloyProvider, EvmClient},
};

fn units(value: U256, decimals: u8) -> String {
    let mut digits = value.to_string();
    let decimals = usize::from(decimals);
    if decimals == 0 {
        return digits;
    }
    if digits.len() <= decimals {
        digits = format!("{digits:0>width$}", width = decimals + 1);
    }
    digits.insert(digits.len() - decimals, '.');
    digits
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let mut args = std::env::args().skip(1);
    let owner: Address = common::arg(&mut args, "owner")?;
    let token: Address = common::arg(&mut args, "ERC-20 token address")?;
    let evm = EvmClient::new(NetworkConfig::new(Network::Testnet))?;
    println!("chain_id={}", evm.check_chain_id().await?);
    println!(
        "native={}",
        units(evm.provider().get_balance(owner).await?, 18)
    );
    let decimals = evm.decimals(token).await?;
    println!(
        "token={token} decimals={decimals} balance={}",
        units(evm.token_balance(token, owner).await?, decimals)
    );
    Ok(())
}
