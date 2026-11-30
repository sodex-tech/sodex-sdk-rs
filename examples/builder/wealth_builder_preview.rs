#[path = "../common/mod.rs"]
mod common;

use alloy::{sol, sol_types::SolCall};
use sodex_sdk::{
    Address, B256, NetworkConfig, U256,
    evm::{
        ContractCall, EvmClient,
        vault::{BuilderFeeData, DirectVaultAction, Vault},
    },
    wealth::WealthClient,
};
sol! {function getMaxFeeRate(address user,address builder) external view returns (uint256);}

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let mut args = std::env::args().skip(1);
    let id: String = common::arg(&mut args, "fund ID")?;
    let config = NetworkConfig::default();
    let fund = WealthClient::new(config.clone())?
        .fund_detail(&id, &[])
        .await?;
    match fund.fund_summary.fund_type.as_str() {
        "clob" => {
            println!("use order_with_builder for this order-book asset");
            return Ok(());
        }
        "bridged_vault" => {
            println!("bridged vaults do not accept builder fees");
            return Ok(());
        }
        "escrow_vault" => {}
        other => return Err(format!("unsupported fund type {other}").into()),
    }
    let owner = common::arg(&mut args, "owner")?;
    let builder: Address = common::arg(&mut args, "builder address")?;
    let fee_rate = common::arg(&mut args, "fee rate")?;
    let max_fee_rate = common::arg(&mut args, "cap update, 0 to retain current cap")?;
    let shares = common::arg(&mut args, "raw shares")?;
    let evm = EvmClient::new(config)?;
    evm.check_chain_id().await?;
    let vault = Vault::from_fund(&serde_json::to_value(&fund)?)?;
    let packed = BuilderFeeData {
        builder,
        fee_rate,
        max_fee_rate,
    }
    .encode()?;
    let registry = "0x638c784760FD1eE465F1bDaF721268ACA24D5A22".parse()?;
    let query = ContractCall {
        from: Some(owner),
        to: registry,
        value: U256::ZERO,
        data: getMaxFeeRateCall {
            user: owner,
            builder,
        }
        .abi_encode()
        .into(),
    };
    let cap = getMaxFeeRateCall::abi_decode_returns(&evm.call(&query).await?)?;
    let effective = if max_fee_rate == 0 {
        cap
    } else {
        U256::from(max_fee_rate)
    }
    .min(U256::from(fee_rate));
    println!(
        "builderFeeData={packed} decoded={:?} current_cap={cap} expected locked rate={effective}/100000; actual payment is determined at claim",
        BuilderFeeData::decode(packed)?
    );
    let call = vault.direct(
        owner,
        DirectVaultAction::Redeem {
            receiver: owner,
            shares,
            builder_fee: packed,
            referral: B256::ZERO,
        },
    )?;
    println!("preview={}", serde_json::to_string(&call)?);
    println!("simulation={}", evm.call(&call).await?);
    Ok(())
}
