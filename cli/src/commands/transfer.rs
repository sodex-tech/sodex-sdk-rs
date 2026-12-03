use super::{
    invalid,
    orders::{Write, submit_or_preview},
    wallet,
};

use alloy::network::EthereumWallet;
use clap::{Subcommand, ValueEnum};
use serde_json::{Value, json};
use sodex_sdk::{
    Address, Decimal, Market, NetworkConfig, Result, U256,
    evm::{EvmClient, FeeCaps, trading_deposit},
    trading::{
        TradingClient,
        transfer::{Transfer as TradingTransfer, TransferRoute},
    },
};
use std::path::PathBuf;

#[derive(Clone, Copy, ValueEnum)]
pub enum Route {
    SpotToPerps,
    SpotToEvm,
    PerpsToSpot,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Destination {
    Spot,
    Perps,
}

#[derive(Subcommand)]
pub enum Transfer {
    /// Transfer funds through the Trading gateway.
    Trading {
        #[arg(value_enum)]
        route: Route,
        #[arg(long)]
        id: u64,
        #[arg(long)]
        account_id: u64,
        #[arg(long)]
        coin_id: u64,
        #[arg(long, value_parser = super::parse_strict_decimal)]
        amount: Decimal,
        #[command(flatten)]
        auth: Write,
    },
    /// Deposit a ValueChain asset into the sender's trading account.
    EvmDeposit {
        #[arg(value_enum)]
        destination: Destination,
        #[arg(long)]
        from: Address,
        /// Use the zero address for the native token.
        #[arg(long)]
        token: Address,
        /// Amount in base units of the token.
        #[arg(long)]
        raw_amount: U256,
        /// Maximum EIP-1559 fee in wei per gas.
        #[arg(long)]
        max_fee_per_gas: Option<u128>,
        /// Maximum priority fee in wei per gas.
        #[arg(long)]
        max_priority_fee_per_gas: Option<u128>,
        /// Maximum gas cost in wei, excluding the deposit amount.
        #[arg(long)]
        max_total_fee: Option<u128>,
        #[arg(long)]
        dry_run: bool,
        /// Foundry keystore name or encrypted wallet file path.
        #[arg(long, required_unless_present = "dry_run")]
        keystore: Option<PathBuf>,
    },
}

pub async fn transfer(config: NetworkConfig, command: Transfer) -> Result<Value> {
    Ok(match command {
        Transfer::Trading {
            route,
            id,
            account_id,
            coin_id,
            amount,
            auth,
        } => {
            let route = match route {
                Route::SpotToPerps => TransferRoute::SpotToPerps,
                Route::SpotToEvm => TransferRoute::SpotToEvm,
                Route::PerpsToSpot => TransferRoute::PerpsToSpot,
            };
            let client = TradingClient::new(config)?;
            let coin = client
                .transfer_coins(route.market())
                .await?
                .into_iter()
                .find(|coin| coin.id == coin_id)
                .ok_or_else(|| invalid("coin ID is not listed for source market"))?;
            let action = TradingTransfer {
                id,
                from_account_id: account_id,
                coin,
                amount,
                route,
            }
            .prepare(client.config().network())?;
            submit_or_preview(&client, &action, auth).await?
        }
        Transfer::EvmDeposit {
            destination,
            from,
            token,
            raw_amount,
            max_fee_per_gas,
            max_priority_fee_per_gas,
            max_total_fee,
            dry_run,
            keystore,
        } => {
            let market = match destination {
                Destination::Spot => Market::Spot,
                Destination::Perps => Market::Perps,
            };
            let caps = FeeCaps {
                max_fee_per_gas,
                max_priority_fee_per_gas,
                max_total_fee,
            };
            let call = trading_deposit(from, token, raw_amount, market)?;
            if dry_run {
                json!({"status":"preview","network":config.network(),"source":"evm","destination":market,
                    "asset":token,"raw_amount":raw_amount.to_string(),"call":call,"fee_caps":caps})
            } else {
                let signer = wallet::load(
                    keystore
                        .as_deref()
                        .ok_or_else(|| invalid("keystore is required"))?,
                )?;
                if signer.address() != from {
                    return Err(invalid("sender does not match the keystore"));
                }
                let tx_hash = EvmClient::new(config)?
                    .send_call_with_caps(EthereumWallet::from(signer), from, &call, caps)
                    .await?;
                json!({"status":"submitted","tx_hash":tx_hash,"destination":market,"fee_caps":caps})
            }
        }
    })
}
