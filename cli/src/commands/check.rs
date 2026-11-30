use super::{invalid, orders};

use clap::{Subcommand, ValueEnum};
use serde_json::{Value, json};
use sodex_sdk::{
    Address, B256, Market, NetworkConfig, Result,
    evm::EvmClient,
    mirror::MirrorClient,
    relayer::RelayerClient,
    rewards::{RewardQuery, RewardsClient},
    trading::TradingClient,
    wealth::WealthClient,
};

#[derive(Subcommand)]
pub enum Check {
    /// Verify ValueChain RPC reachability and chain ID.
    Evm,
    /// Diagnose a Mainnet service without submitting writes.
    Service {
        #[arg(value_enum)]
        service: Service,
        #[arg(long)]
        tx_hash: Option<B256>,
    },
    /// Verify an account and optionally compare a local signer with its owner or API key.
    Trading {
        #[arg(value_enum)]
        market: orders::MarketArg,
        #[arg(long)]
        owner: Address,
        #[arg(long)]
        account_id: u64,
        /// Foundry keystore name or encrypted wallet file path.
        #[arg(long)]
        keystore: Option<std::path::PathBuf>,
        #[arg(long, requires = "keystore")]
        api_key_name: Option<String>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Service {
    Mirror,
    Wealth,
    Relayer,
    Rewards,
}

async fn check_service(
    config: NetworkConfig,
    service: Service,
    tx_hash: Option<B256>,
) -> Result<Value> {
    let name = service.to_possible_value().expect("enum value");
    let network = config.network();
    match service {
        Service::Mirror => {
            MirrorClient::new(config)?.assets(None).await?;
        }
        Service::Wealth => {
            WealthClient::new(config)?.health().await?;
        }
        Service::Relayer => {
            let client = RelayerClient::new(config)?;
            let hash =
                tx_hash.ok_or_else(|| invalid("provide a previously relayed transaction hash"))?;
            client.status(hash).await?;
        }
        Service::Rewards => {
            RewardsClient::new(config)?
                .query(RewardQuery::VolumeWeights, &[], None)
                .await?;
        }
    }
    Ok(json!({"network":network,"service":name.get_name(),"status":"reachable"}))
}

pub async fn check(config: NetworkConfig, command: Option<Check>) -> Result<Value> {
    let network = config.network();
    match command {
        Some(Check::Evm) => {
            let rpc = config.rpc().to_string();
            let chain_id = EvmClient::new(config)?.check_chain_id().await?;
            Ok(json!({"network":network, "rpc":rpc, "chain_id":chain_id, "status":"reachable"}))
        }
        Some(Check::Service { service, tx_hash }) => check_service(config, service, tx_hash).await,
        Some(Check::Trading {
            market,
            owner,
            account_id,
            keystore,
            api_key_name,
        }) => {
            orders::check_account(
                TradingClient::new(config)?,
                market.into(),
                owner,
                account_id,
                keystore,
                api_key_name,
            )
            .await
        }
        None => {
            let origin = config.gateway().to_string();
            let client = TradingClient::new(config)?;
            let (spot, perps) =
                tokio::try_join!(client.symbols(Market::Spot), client.symbols(Market::Perps))?;
            Ok(
                json!({"network":network, "gateway":origin, "status":"reachable", "spot_markets":spot.len(), "perps_markets":perps.len()}),
            )
        }
    }
}
