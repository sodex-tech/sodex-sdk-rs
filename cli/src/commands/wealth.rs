use super::{QueryPair, invalid, load, query, wallet};

use alloy::network::EthereumWallet;
use clap::{Args, Subcommand, ValueEnum};
use serde_json::{Value, json};
use sodex_sdk::{
    Address, B256, NetworkConfig, Result, U256,
    evm::{
        EvmClient,
        vault::{DirectVaultAction, Vault},
    },
    relayer::{RelayCall, RelayerClient},
    wealth::{FundQuery, UserQuery, WealthClient},
};
use std::path::PathBuf;

#[derive(Subcommand)]
pub enum Wealth {
    Health {
        #[arg(long = "query", short)]
        params: Vec<QueryPair>,
    },
    LegacyFundInfo {
        #[arg(long = "query", short)]
        params: Vec<QueryPair>,
    },
    Funds {
        #[arg(long = "query", short)]
        params: Vec<QueryPair>,
    },
    Markets {
        #[arg(long = "query", short)]
        params: Vec<QueryPair>,
    },
    Fund {
        id: String,
        #[arg(value_enum, default_value = "info")]
        kind: FundPart,
        #[arg(long = "query", short)]
        params: Vec<QueryPair>,
    },
    User {
        owner: Address,
        #[arg(value_enum)]
        kind: UserPart,
        #[arg(long)]
        plan_index: Option<String>,
        #[arg(long = "query", short)]
        params: Vec<QueryPair>,
    },
    Rfq {
        id: String,
        file: PathBuf,
        #[arg(long)]
        dry_run: bool,
    },
    Vault {
        id: String,
        #[command(subcommand)]
        command: VaultCommand,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub enum FundPart {
    Info,
    PriceHistory,
    #[value(alias = "dca")]
    DcaHistory,
    TradingStatus,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum UserPart {
    Positions,
    #[value(alias = "pending")]
    InFlight,
    Pnl,
    PnlHistory,
    Tvl,
    FundDetails,
    SubscriptionDetails,
    #[value(alias = "recurring")]
    RecurringBuys,
    RecurringExecutions,
}

#[derive(Subcommand)]
pub enum VaultCommand {
    Info,
    DepositIds {
        owner: Address,
    },
    ShareBalance {
        owner: Address,
    },
    Direct {
        #[arg(value_enum)]
        action: DirectAction,
        #[arg(long)]
        owner: Address,
        #[arg(long)]
        receiver: Option<Address>,
        #[arg(long)]
        amount: Option<U256>,
        #[arg(long)]
        request_id: Option<U256>,
        #[arg(long)]
        referral: Option<B256>,
        #[arg(long)]
        builder_fee_data: Option<B256>,
        #[command(flatten)]
        authorization: LocalWrite,
    },
    Relay {
        #[arg(value_enum)]
        action: RelayAction,
        #[arg(long)]
        owner: Address,
        #[arg(long)]
        amount: U256,
        #[arg(long)]
        deadline: U256,
        #[arg(long)]
        integration_id: String,
        #[arg(long)]
        referral: Option<B256>,
        #[arg(long)]
        permit: bool,
        #[command(flatten)]
        authorization: LocalWrite,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub enum DirectAction {
    Approve,
    Deposit,
    Redeem,
    ClaimDeposit,
    ClaimRedeem,
    ClaimDelayedRedeem,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum RelayAction {
    Deposit,
    Redeem,
}

#[derive(Args)]
pub struct LocalWrite {
    #[arg(long)]
    dry_run: bool,
    /// Foundry keystore name or encrypted wallet file path.
    #[arg(long, required_unless_present = "dry_run")]
    keystore: Option<PathBuf>,
}

fn reject_query(params: &[QueryPair], endpoint: &str) -> Result<()> {
    if !params.is_empty() {
        return Err(invalid(format!("{endpoint} does not accept --query")));
    }
    Ok(())
}

fn validate_rfq(body: &Value) -> Result<()> {
    let field = |key: &str| body[key].as_str().map(str::trim).unwrap_or_default();
    let side = field("side");
    if !side.eq_ignore_ascii_case("buy") && !side.eq_ignore_ascii_case("sell") {
        return Err(invalid("RFQ side must be buy or sell"));
    }
    let owner = field("owner");
    if !owner
        .strip_prefix("0x")
        .or_else(|| owner.strip_prefix("0X"))
        .is_some_and(|hex| hex.len() == 40 && hex.parse::<Address>().is_ok())
    {
        return Err(invalid("RFQ owner must be an EVM address"));
    }
    let amount = field("payAmount");
    if !amount.bytes().all(|b| b.is_ascii_digit()) || amount.trim_start_matches('0').is_empty() {
        return Err(invalid(
            "RFQ payAmount must be a positive integer decimal string",
        ));
    }
    Ok(())
}

pub async fn wealth(config: NetworkConfig, command: Wealth) -> Result<Value> {
    let client = WealthClient::new(config.clone())?;
    match command {
        Wealth::Health { params } => {
            reject_query(&params, "health")?;
            client.health().await
        }
        Wealth::LegacyFundInfo { params } => match params.as_slice() {
            [QueryPair(key, id)] if key == "fundId" && !id.is_empty() => {
                client.legacy_assets(Some(id), &[]).await
            }
            _ => Err(invalid("legacy-fund-info requires --query fundId=ID")),
        },
        Wealth::Funds { params } => {
            reject_query(&params, "funds")?;
            client.funds_json(&[]).await
        }
        Wealth::Markets { params } => {
            reject_query(&params, "markets")?;
            client.markets_json(&[]).await
        }
        Wealth::Fund { id, kind, params } => {
            if matches!(kind, FundPart::Info | FundPart::TradingStatus) {
                reject_query(
                    &params,
                    kind.to_possible_value().expect("enum value").get_name(),
                )?;
            }
            let kind = match kind {
                FundPart::Info => FundQuery::Info,
                FundPart::PriceHistory => FundQuery::PriceHistory,
                FundPart::DcaHistory => FundQuery::DcaHistory,
                FundPart::TradingStatus => FundQuery::TradingStatus,
            };
            client.fund_json(&id, kind, &query(&params)).await
        }
        Wealth::User {
            owner,
            kind,
            plan_index,
            params,
        } => {
            if matches!(
                kind,
                UserPart::Positions | UserPart::InFlight | UserPart::Pnl | UserPart::Tvl
            ) {
                reject_query(
                    &params,
                    kind.to_possible_value().expect("enum value").get_name(),
                )?;
            }
            if plan_index.is_some() && !matches!(kind, UserPart::RecurringExecutions) {
                return Err(invalid(
                    "--plan-index is only supported for recurring-executions",
                ));
            }
            let kind = match kind {
                UserPart::SubscriptionDetails => UserQuery::SubscriptionDetails,
                UserPart::Positions => UserQuery::Positions,
                UserPart::InFlight => UserQuery::InFlight,
                UserPart::Pnl => UserQuery::Pnl,
                UserPart::PnlHistory => UserQuery::PnlHistory,
                UserPart::Tvl => UserQuery::Tvl,
                UserPart::FundDetails => UserQuery::FundDetails,
                UserPart::RecurringBuys => UserQuery::RecurringBuys,
                UserPart::RecurringExecutions => {
                    return client
                        .recurring_executions_by_index(
                            owner,
                            plan_index
                                .as_deref()
                                .ok_or_else(|| invalid("provide --plan-index"))?,
                            &query(&params),
                        )
                        .await;
                }
            };
            client.user_json(owner, kind, &query(&params)).await
        }
        Wealth::Rfq { id, file, dry_run } => {
            let body: Value = load(&file)?;
            validate_rfq(&body)?;
            if dry_run {
                return Ok(
                    json!({"status":"preview","network":config.network(),"fund":id,"request":body}),
                );
            }
            client.rfq_quote(&id, &body).await
        }
        Wealth::Vault { id, command } => {
            if matches!(
                command,
                VaultCommand::Direct {
                    action: DirectAction::Approve,
                    receiver: Some(_),
                    ..
                }
            ) {
                return Err(invalid(
                    "approve uses the Vault as spender and does not accept --receiver",
                ));
            }
            let fund = client.fund_json(&id, FundQuery::Info, &[]).await?;
            vault(config, &id, Vault::from_fund(&fund)?, command).await
        }
    }
}

async fn vault(
    config: NetworkConfig,
    fund: &str,
    vault: Vault,
    command: VaultCommand,
) -> Result<Value> {
    let evm = EvmClient::new(config.clone())?;
    match command {
        VaultCommand::Info => {
            evm.check_chain_id().await?;
            let info = vault.info(&evm).await?;
            Ok(
                json!({"fund":fund,"network":config.network(),"vault":vault,"min_deposit":info.min_deposit.to_string(),
                "min_redeem_shares":info.min_redeem_shares.to_string(),"next_deposit_request_id":info.next_deposit_request_id.to_string()}),
            )
        }
        VaultCommand::DepositIds { owner } => Ok(json!(
            vault
                .deposit_ids(&evm, owner)
                .await?
                .iter()
                .map(U256::to_string)
                .collect::<Vec<_>>()
        )),
        VaultCommand::ShareBalance { owner } => {
            Ok(json!(vault.share_balance(&evm, owner).await?.to_string()))
        }
        VaultCommand::Direct {
            action,
            owner,
            receiver,
            amount,
            request_id,
            referral,
            builder_fee_data,
            authorization,
        } => {
            let name = action.to_possible_value().expect("enum value");
            let approve = matches!(action, DirectAction::Approve);
            let receiver = receiver.unwrap_or(owner);
            let referral = referral.unwrap_or_default();
            let builder_fee = builder_fee_data.unwrap_or_default();
            let claim = matches!(
                action,
                DirectAction::ClaimDeposit
                    | DirectAction::ClaimRedeem
                    | DirectAction::ClaimDelayedRedeem
            );
            if (claim && amount.is_some()) || (!claim && request_id.is_some()) {
                return Err(invalid(
                    "claims take a request ID; approval, deposit and redeem take a raw amount",
                ));
            }
            let raw_amount = amount.map(|value| value.to_string());
            let raw_request_id = request_id.map(|value| value.to_string());
            let amount = || amount.ok_or_else(|| invalid("provide --amount in raw units"));
            let id = || request_id.ok_or_else(|| invalid("provide --request-id"));
            let action = match action {
                DirectAction::Approve => DirectVaultAction::Approve { amount: amount()? },
                DirectAction::Deposit => DirectVaultAction::Deposit {
                    assets: amount()?,
                    receiver,
                    builder_fee,
                    referral,
                },
                DirectAction::Redeem => DirectVaultAction::Redeem {
                    shares: amount()?,
                    receiver,
                    builder_fee,
                    referral,
                },
                DirectAction::ClaimDeposit => DirectVaultAction::ClaimDeposit {
                    receiver,
                    id: id()?,
                },
                DirectAction::ClaimRedeem => DirectVaultAction::ClaimRedeem {
                    receiver,
                    id: id()?,
                },
                DirectAction::ClaimDelayedRedeem => DirectVaultAction::ClaimDelayedRedeem {
                    receiver,
                    id: id()?,
                },
            };
            let call = vault.direct(owner, action)?;
            if authorization.dry_run {
                let mut preview = json!({"status":"preview","fund":fund,"network":config.network(),
                    "action":name.get_name(),"owner":owner,"raw_amount":raw_amount,"request_id":raw_request_id,
                    "vault":vault,"call":call});
                if approve {
                    preview["spender"] = json!(vault.address);
                    preview["token"] = json!(vault.asset);
                } else {
                    preview["receiver"] = json!(receiver);
                }
                return Ok(preview);
            }
            let signer = load_owner(authorization, owner)?;
            let hash = evm.send_call(&call, EthereumWallet::from(signer)).await?;
            Ok(json!({"status":"submitted","fund":fund,"tx_hash":hash}))
        }
        VaultCommand::Relay {
            action,
            owner,
            amount,
            deadline,
            integration_id,
            referral,
            permit,
            authorization,
        } => {
            if owner.is_zero()
                || amount.is_zero()
                || deadline.is_zero()
                || integration_id.trim().is_empty()
                || (permit && matches!(action, RelayAction::Redeem))
            {
                return Err(invalid(
                    "relay requires owner, amount, deadline and integration ID; permit is for deposits",
                ));
            }
            let referral = referral.unwrap_or_default();
            if authorization.dry_run {
                return Ok(
                    json!({"status":"preview","network":config.network(),"fund":fund,
                    "action":action.to_possible_value().expect("enum value").get_name(),"target":vault.address,
                    "asset":vault.asset,"owner":owner,"raw_amount":amount.to_string(),"deadline":deadline.to_string(),"permit":permit,"referral":referral}),
                );
            }
            let signer = load_owner(authorization, owner)?;
            let calldata = match action {
                RelayAction::Deposit => {
                    vault
                        .relayed_deposit(&evm, &signer, amount, deadline, referral, permit)
                        .await?
                }
                RelayAction::Redeem => {
                    vault
                        .relayed_redeem(&evm, &signer, amount, deadline, referral)
                        .await?
                }
            };
            let call = RelayCall {
                target: vault.address,
                calldata,
                integration_id,
            };
            let hash = RelayerClient::new(config)?.submit(&call).await?;
            Ok(json!({"status":"submitted","fund":fund,"tx_hash":hash}))
        }
    }
}

fn load_owner(auth: LocalWrite, owner: Address) -> Result<alloy::signers::local::PrivateKeySigner> {
    let signer = wallet::load(
        auth.keystore
            .as_deref()
            .ok_or_else(|| invalid("provide --keystore"))?,
    )?;
    if signer.address() != owner {
        return Err(invalid("owner does not match the selected signer"));
    }
    Ok(signer)
}

#[cfg(test)]
mod tests {
    use super::*;

    use alloy::{primitives::Bytes, sol_types::SolCall};
    use sodex_sdk::ErrorKind;
    use sodex_sdk::Network;

    #[tokio::test]
    async fn approval_preview_matches_erc20_calldata_and_rejects_receiver() {
        alloy::sol! { function approve(address spender, uint256 amount); }
        let owner = Address::repeat_byte(1);
        let contract = Vault {
            address: Address::repeat_byte(2),
            asset: Address::repeat_byte(3),
        };
        let command = |receiver| VaultCommand::Direct {
            action: DirectAction::Approve,
            owner,
            receiver,
            amount: Some(U256::from(23)),
            request_id: None,
            referral: None,
            builder_fee_data: None,
            authorization: LocalWrite {
                dry_run: true,
                keystore: None,
            },
        };
        let config = NetworkConfig::new(Network::Mainnet);
        let preview = vault(config.clone(), "CXMT", contract, command(None))
            .await
            .unwrap();
        let data: Bytes = serde_json::from_value(preview["call"]["data"].clone()).unwrap();
        let decoded = approveCall::abi_decode(&data).unwrap();
        assert_eq!(preview["spender"], json!(decoded.spender));
        assert_eq!(preview["raw_amount"], decoded.amount.to_string());
        assert_eq!(preview["token"], preview["call"]["to"]);
        assert!(preview.get("receiver").is_none());
        assert_eq!(
            wealth(
                config,
                Wealth::Vault {
                    id: "CXMT".into(),
                    command: command(Some(owner))
                }
            )
            .await
            .unwrap_err()
            .kind,
            ErrorKind::InvalidInput
        );
    }
}
