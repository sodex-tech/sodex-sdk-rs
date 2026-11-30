use alloy::primitives::Bytes;
use clap::Subcommand;
use serde_json::{Value, json};
use sodex_sdk::{
    Address, B256, NetworkConfig, Result,
    relayer::{RelayCall, RelayedSubmission, RelayerClient},
};

#[derive(Subcommand)]
pub enum Relayer {
    Status {
        hash: B256,
    },
    Submit {
        target: Address,
        calldata: Bytes,
        #[arg(long)]
        integration_id: String,
        #[arg(long)]
        dry_run: bool,
    },
}

pub async fn relayer(config: NetworkConfig, command: Relayer) -> Result<Value> {
    let client = RelayerClient::new(config.clone())?;
    match command {
        Relayer::Status { hash } => client.status(hash).await,
        Relayer::Submit {
            target,
            calldata,
            integration_id,
            dry_run,
        } => {
            let call = RelayCall {
                target,
                calldata,
                integration_id,
            };
            if dry_run {
                return Ok(
                    json!({"status":"preview","network":config.network(),"request":call.preview()?}),
                );
            }
            let tx_hash = client.submit(&call).await?;
            Ok(json!(RelayedSubmission {
                status: "submitted",
                tx_hash
            }))
        }
    }
}
