use clap::{Parser, ValueEnum};
use serde_json::Value;
use sodex_sdk::{Error, ErrorKind, Market, Network, NetworkConfig};
use std::process::ExitCode;

mod commands;
mod output;

use commands::{
    account, check, evm, market, mirror, orders, relayer, rewards, transfer, wallet, wealth,
};
use output::{Format, TableView, print_result};

#[derive(Clone, Copy, ValueEnum)]
enum NetworkArg {
    Mainnet,
    Testnet,
}

#[derive(Parser)]
#[command(
    name = "sodex",
    version,
    about = "SoDEX trading and ValueChain terminal client"
)]
struct Cli {
    #[arg(long, global = true, value_enum, default_value = "mainnet")]
    network: NetworkArg,
    #[arg(long, global = true, value_enum, default_value = "table")]
    format: Format,
    #[arg(long, global = true, env = "SODEX_GATEWAY_URL", hide_env_values = true)]
    gateway_url: Option<String>,
    #[arg(long, global = true, env = "SODEX_WS_URL", hide_env_values = true)]
    ws_url: Option<String>,
    #[arg(long, global = true, env = "SODEX_RPC_URL", hide_env_values = true)]
    rpc_url: Option<String>,
    /// Maximum HTTP response body size in bytes.
    #[arg(long, global = true, value_name = "BYTES")]
    max_response_bytes: Option<usize>,
    #[command(subcommand)]
    command: Command,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Probe configured SoDEX endpoints.
    Check {
        #[command(subcommand)]
        service: Option<check::Check>,
    },
    /// Read gateway time, status, and trading calendars.
    Gateway {
        #[command(subcommand)]
        command: market::Gateway,
    },
    /// Spot markets, accounts, and subscriptions.
    Spot {
        #[command(subcommand)]
        command: market::Trading,
    },
    /// Perpetual markets, accounts, and subscriptions.
    Perps {
        #[command(subcommand)]
        command: market::Trading,
    },
    /// Public Trading API user queries.
    Public {
        address: sodex_sdk::Address,
        #[arg(value_enum)]
        kind: account::PublicData,
        #[arg(long)]
        account_id: Option<u64>,
        #[arg(long)]
        limit: Option<u32>,
        #[arg(long, value_enum)]
        market: Option<orders::MarketArg>,
        #[arg(long)]
        symbol: Option<String>,
    },
    /// Manage local encrypted signing wallets.
    Wallet {
        #[command(subcommand)]
        command: wallet::Wallet,
    },
    /// Query, register, or revoke Trading API keys.
    ApiKey {
        #[command(subcommand)]
        command: orders::ApiKey,
    },
    /// Move assets between Trading and ValueChain.
    Transfer {
        #[command(subcommand)]
        command: transfer::Transfer,
    },
    /// Manage Mirror custody addresses and external settlement.
    Mirror {
        #[command(subcommand)]
        command: mirror::Mirror,
    },
    /// Discover funds, portfolio data and Vault operations.
    Wealth {
        #[command(subcommand)]
        command: wealth::Wealth,
    },
    /// Submit or track allowlisted ValueChain calls.
    Relayer {
        #[command(subcommand)]
        command: relayer::Relayer,
    },
    /// Wallet authentication, rewards and points.
    Rewards {
        #[command(subcommand)]
        command: rewards::Rewards,
    },
    /// ValueChain Ethereum JSON-RPC queries.
    Evm {
        #[command(subcommand)]
        command: evm::Evm,
    },
}

impl Cli {
    fn config(&self) -> sodex_sdk::Result<NetworkConfig> {
        let mut config = NetworkConfig::new(match self.network {
            NetworkArg::Mainnet => Network::Mainnet,
            NetworkArg::Testnet => Network::Testnet,
        });
        if let Some(url) = &self.gateway_url {
            config = config.with_gateway(url)?;
        }
        if let Some(url) = &self.ws_url {
            config = config.with_websocket(url)?;
        }
        if let Some(url) = &self.rpc_url {
            config = config.with_rpc(url)?;
        }
        if let Some(bytes) = self.max_response_bytes {
            config = config.with_max_response_bytes(bytes)?;
        }
        Ok(config)
    }
}

async fn run(cli: Cli) -> sodex_sdk::Result<Option<Value>> {
    if let Command::Wallet { command } = cli.command {
        return wallet::run(command).map(Some);
    }
    let config = cli.config()?;
    match cli.command {
        Command::Check { service } => check::check(config, service).await.map(Some),
        Command::Gateway { command } => market::gateway(config, command).await.map(Some),
        Command::Spot { command } => market::trading(config, Market::Spot, command).await,
        Command::Perps { command } => market::trading(config, Market::Perps, command).await,
        Command::Public {
            address,
            kind,
            account_id,
            limit,
            market,
            symbol,
        } => account::public(
            config,
            address,
            kind,
            account_id,
            limit,
            market,
            symbol.as_deref(),
        )
        .await
        .map(Some),
        Command::Wallet { .. } => unreachable!("local wallet handled before network configuration"),
        Command::ApiKey { command } => {
            orders::api_key(sodex_sdk::trading::TradingClient::new(config)?, command)
                .await
                .map(Some)
        }
        Command::Transfer { command } => transfer::transfer(config, command).await.map(Some),
        Command::Mirror { command } => mirror::mirror(config, command).await.map(Some),
        Command::Wealth { command } => wealth::wealth(config, command).await.map(Some),
        Command::Relayer { command } => relayer::relayer(config, command).await.map(Some),
        Command::Rewards { command } => rewards::rewards(config, command).await.map(Some),
        Command::Evm { command } => evm::evm(config, command).await.map(Some),
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().collect();
    let machine = args
        .iter()
        .map(|arg| arg.to_string_lossy())
        .collect::<Vec<_>>();
    let machine = machine
        .iter()
        .enumerate()
        .filter_map(|(index, arg)| {
            arg.strip_prefix("--format=").or_else(|| {
                if arg == "--format" {
                    machine.get(index + 1).map(|value| value.as_ref())
                } else {
                    None
                }
            })
        })
        .next_back()
        .and_then(|format| match format {
            "json" => Some(Format::Json),
            "jsonl" => Some(Format::Jsonl),
            _ => None,
        });

    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(error) if error.use_stderr() => {
            if let Some(format) = machine {
                return print_result(
                    Err(Error::new(ErrorKind::InvalidInput, error.to_string())),
                    format,
                    TableView::Data,
                );
            }
            error.exit();
        }
        Err(error) => error.exit(),
    };
    let (format, table_view) = match &cli.command {
        Command::Spot {
            command: market::Trading::Markets { .. },
        }
        | Command::Perps {
            command: market::Trading::Markets { .. },
        } => (cli.format, TableView::Markets),
        Command::Spot {
            command: market::Trading::Book { .. },
        }
        | Command::Perps {
            command: market::Trading::Book { .. },
        } => (cli.format, TableView::Book),
        Command::Spot {
            command: market::Trading::Stream { .. },
        }
        | Command::Perps {
            command: market::Trading::Stream { .. },
        } => (Format::Jsonl, TableView::Data),
        _ => (cli.format, TableView::Data),
    };
    match run(cli).await {
        Ok(None) => ExitCode::SUCCESS,
        result => print_result(
            result.map(|value| value.expect("single response")),
            format,
            table_view,
        ),
    }
}

#[cfg(test)]
#[test]
fn command_schema_is_valid() {
    use clap::CommandFactory;
    Cli::command().debug_assert();
}
