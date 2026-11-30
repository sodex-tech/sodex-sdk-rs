#[path = "../common/mod.rs"]
mod common;

use alloy::network::EthereumWallet;
use sodex_sdk::{
    Address, Network, NetworkConfig, U256,
    evm::{ContractCall, EvmClient},
};

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let mut args = std::env::args().skip(1);
    let owner: Address = common::arg(&mut args, "owner")?;
    let options = common::WriteOptions::parse(args)?;
    let evm = EvmClient::new(NetworkConfig::new(Network::Testnet))?;
    println!("chain_id={}", evm.check_chain_id().await?);
    let call = ContractCall {
        from: Some(owner),
        to: owner,
        data: Default::default(),
        value: U256::ZERO,
    };
    println!(
        "{}\nsimulation={} gas_estimate={}",
        serde_json::to_string_pretty(&call)?,
        evm.call(&call).await?,
        evm.estimate_gas(&call).await?
    );
    if options.submit {
        let signer = options.signer("SODEX_PRIVATE_KEY")?;
        if signer.address() != owner {
            return Err("use the owner's testnet wallet".into());
        }
        let hash = evm.send_call(&call, EthereumWallet::from(signer)).await?;
        common::chain::receipt(&evm, hash).await?;
    }
    Ok(())
}
