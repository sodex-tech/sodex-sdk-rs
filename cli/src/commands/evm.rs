use alloy::primitives::Bytes;
use clap::Subcommand;
use serde_json::{Value, json};
use sodex_sdk::evm::{AlloyProvider, ContractCall, EvmClient, inspect_signed_transaction};
use sodex_sdk::{Address, B256, Error, NetworkConfig, Result, U256};

#[derive(Subcommand)]
pub enum Evm {
    Call {
        to: Address,
        data: alloy::primitives::Bytes,
        #[arg(long)]
        from: Option<Address>,
        #[arg(long, default_value = "0")]
        value: sodex_sdk::U256,
    },
    EstimateGas {
        to: Address,
        data: alloy::primitives::Bytes,
        #[arg(long)]
        from: Option<Address>,
        #[arg(long, default_value = "0")]
        value: sodex_sdk::U256,
    },
    Broadcast {
        data: alloy::primitives::Bytes,
        #[arg(long)]
        dry_run: bool,
    },
    ChainId,
    BlockNumber,
    Block {
        number: u64,
    },
    Balance {
        address: Address,
    },
    Transaction {
        hash: B256,
    },
    Receipt {
        hash: B256,
    },
    Decimals {
        token: Address,
    },
    TokenBalance {
        token: Address,
        address: Address,
    },
    Allowance {
        token: Address,
        owner: Address,
        spender: Address,
    },
}

pub async fn evm(config: NetworkConfig, command: Evm) -> Result<Value> {
    if let Evm::Broadcast { data, dry_run } = command {
        return broadcast(config, data, dry_run).await;
    }
    let evm = EvmClient::new(config)?;
    let provider = evm.provider();
    Ok(match command {
        Evm::Broadcast { .. } => unreachable!("broadcast handled before provider creation"),
        Evm::Call {
            to,
            data,
            from,
            value,
        } => json!(evm.call(&contract_call(to, data, value, from)).await?),
        Evm::EstimateGas {
            to,
            data,
            from,
            value,
        } => json!(
            evm.estimate_gas(&contract_call(to, data, value, from))
                .await?
        ),
        Evm::ChainId => json!(provider.get_chain_id().await.map_err(Error::from)?),
        Evm::BlockNumber => json!(provider.get_block_number().await.map_err(Error::from)?),
        Evm::Block { number } => json!(
            provider
                .get_block_by_number(number.into())
                .await
                .map_err(Error::from)?
        ),
        Evm::Balance { address } => json!(
            provider
                .get_balance(address)
                .await
                .map_err(Error::from)?
                .to_string()
        ),
        Evm::Transaction { hash } => json!(
            provider
                .get_transaction_by_hash(hash)
                .await
                .map_err(Error::from)?
        ),
        Evm::Receipt { hash } => json!(
            provider
                .get_transaction_receipt(hash)
                .await
                .map_err(Error::from)?
        ),
        Evm::Decimals { token } => json!(evm.decimals(token).await?),
        Evm::TokenBalance { token, address } => {
            json!(evm.token_balance(token, address).await?.to_string())
        }
        Evm::Allowance {
            token,
            owner,
            spender,
        } => json!(evm.allowance(token, owner, spender).await?.to_string()),
    })
}

fn contract_call(to: Address, data: Bytes, value: U256, from: Option<Address>) -> ContractCall {
    ContractCall {
        from,
        to,
        data,
        value,
    }
}

async fn broadcast(config: NetworkConfig, data: Bytes, dry_run: bool) -> Result<Value> {
    if dry_run {
        let preview = inspect_signed_transaction(config.network(), &data)?;
        return Ok(json!({"status":"preview","network":config.network(),"transaction":preview}));
    }
    let hash = EvmClient::new(config)?.broadcast(&data).await?;
    Ok(json!({"status":"submitted","tx_hash":hash}))
}
