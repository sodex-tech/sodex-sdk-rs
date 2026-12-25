use super::{invalid, load, wallet};

use clap::Subcommand;
use serde_json::{Value, json};
use sodex_sdk::{
    Address, B256, NetworkConfig, Result, U256,
    evm::EvmClient,
    mirror::{History, MirrorClient, WithdrawalCommand, WithdrawalReference, types::DepositRefund},
};
use std::path::PathBuf;

#[derive(Subcommand)]
pub enum Mirror {
    Assets {
        name: Option<String>,
    },
    UserStatus {
        owner: Address,
    },
    DepositAddress {
        owner: Address,
        chain: String,
    },
    CreateAddress {
        owner: Address,
        /// Omit to request all custody chains.
        #[arg(long)]
        chain: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    History {
        owner: Address,
        #[arg(long)]
        chain: Option<String>,
        #[arg(long)]
        limit: Option<u8>,
        #[arg(long)]
        start: Option<u32>,
        #[arg(long)]
        side: Option<String>,
        #[arg(long)]
        pending: Option<bool>,
        #[arg(long)]
        start_time: Option<u64>,
        #[arg(long)]
        end_time: Option<u64>,
        #[arg(long)]
        token: Option<String>,
        #[arg(long)]
        coin_symbol: Option<String>,
    },
    DepositStatus {
        chain: String,
        tx_hash: String,
    },
    /// Preview or sign and submit an AML-rejected deposit refund JSON file.
    DepositRefund {
        file: PathBuf,
        #[arg(long)]
        dry_run: bool,
        /// Foundry keystore name or encrypted wallet file path.
        #[arg(long, required_unless_present = "dry_run")]
        keystore: Option<PathBuf>,
    },
    WithdrawStatus {
        chain: String,
        #[arg(long, required_unless_present = "tx_hash", conflicts_with = "tx_hash")]
        withdraw_id: Option<String>,
        #[arg(long)]
        tx_hash: Option<B256>,
    },
    /// Preview or sign and submit a withdrawal command JSON file.
    Withdraw {
        owner: Address,
        file: PathBuf,
        #[arg(long)]
        deadline: U256,
        /// Also require this digest to match the locally computed, RPC-verified permit digest.
        #[arg(long)]
        expected_digest: Option<B256>,
        #[arg(long)]
        dry_run: bool,
        /// Foundry keystore name or encrypted wallet file path.
        #[arg(long, required_unless_present = "dry_run")]
        keystore: Option<PathBuf>,
    },
}

pub async fn mirror(config: NetworkConfig, command: Mirror) -> Result<Value> {
    let client = MirrorClient::new(config.clone())?;
    match command {
        Mirror::Assets { name } => client.assets(name.as_deref()).await,
        Mirror::UserStatus { owner } => client.user_status(owner).await,
        Mirror::DepositAddress { owner, chain } => client.deposit_address(owner, &chain).await,
        Mirror::CreateAddress {
            owner,
            chain,
            dry_run,
        } => {
            if dry_run {
                return Ok(
                    json!({"status":"preview","network":config.network(),"owner":owner,"chain":chain}),
                );
            }
            client.create_deposit_address(owner, chain.as_deref()).await
        }
        Mirror::History {
            owner,
            chain,
            limit,
            start,
            side,
            pending,
            start_time,
            end_time,
            token,
            coin_symbol,
        } => {
            client
                .history(
                    owner,
                    &History {
                        chain: chain.as_deref(),
                        limit,
                        start,
                        side: side.as_deref(),
                        pending,
                        start_time,
                        end_time,
                        token: token.as_deref(),
                        coin_symbol: coin_symbol.as_deref(),
                    },
                )
                .await
        }
        Mirror::DepositStatus { chain, tx_hash } => client.deposit_status(&chain, &tx_hash).await,
        Mirror::DepositRefund {
            file,
            dry_run,
            keystore,
        } => {
            let refund: DepositRefund = load(&file)?;
            let signing_message = refund.signing_message()?;
            if dry_run {
                return Ok(json!({
                    "status":"preview", "network":config.network(),
                    "refund":refund, "signing_message":signing_message
                }));
            }
            let signer = wallet::load(
                keystore
                    .as_deref()
                    .ok_or_else(|| invalid("keystore is required"))?,
            )?;
            let signed = refund.sign(&signer).await?;
            let receipt = client.submit_deposit_refund(&signed).await?;
            Ok(json!({
                "status":"submitted",
                "reference":format!("{}:{}:{}", refund.chain, refund.tx_hash, refund.event_index),
                "receipt":receipt
            }))
        }
        Mirror::WithdrawStatus {
            chain,
            withdraw_id,
            tx_hash,
        } => {
            let reference = match (withdraw_id, tx_hash) {
                (Some(id), None) => WithdrawalReference::Id(id),
                (None, Some(hash)) => WithdrawalReference::Transaction(hash),
                _ => return Err(invalid("provide one withdrawal ID or transaction hash")),
            };
            client.withdrawal_status(&chain, &reference).await
        }
        Mirror::Withdraw {
            owner,
            file,
            deadline,
            expected_digest,
            dry_run,
            keystore,
        } => {
            let command: WithdrawalCommand = load(&file)?;
            let data = command.encode()?;
            if dry_run {
                return Ok(
                    json!({"status":"preview","network":config.network(),"owner":owner,"command":command,
                    "raw_amount":command.raw_amount.to_string(),"deadline":deadline.to_string(),"cmd_data":data,"expected_digest":expected_digest,"digest_verified":false}),
                );
            }
            let signer = wallet::load(
                keystore
                    .as_deref()
                    .ok_or_else(|| invalid("keystore is required"))?,
            )?;
            if signer.address() != owner {
                return Err(invalid("withdrawal owner does not match the keystore"));
            }
            let signed = command
                .sign_with_verifier(
                    &EvmClient::new(config)?,
                    &signer,
                    deadline,
                    |hash, _, _, _| {
                        if expected_digest.is_some_and(|expected| hash != expected) {
                            return Err(invalid(
                                "Mirror permit digest differs from the expected digest",
                            ));
                        }
                        Ok(())
                    },
                )
                .await?;
            let data = client.submit_withdrawal(owner, &signed).await?;
            Ok(json!({"status":"submitted","receipt":data}))
        }
    }
}
