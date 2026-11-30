use super::{QueryPair, invalid, load, query, wallet};

use clap::{Subcommand, ValueEnum};
use serde_json::{Value, json};
use sodex_sdk::{
    Error, ErrorKind, NetworkConfig, Result,
    rewards::{RewardAction, RewardQuery, RewardsClient},
};
use std::path::{Path, PathBuf};

#[derive(Subcommand)]
pub enum Rewards {
    Login {
        /// Foundry keystore name or encrypted wallet file path.
        #[arg(long)]
        keystore: PathBuf,
        #[arg(long)]
        token_file: PathBuf,
    },
    Query {
        #[arg(value_enum)]
        kind: RewardPart,
        #[arg(long)]
        id: Option<String>,
        #[arg(long = "query", short)]
        params: Vec<QueryPair>,
        #[arg(long)]
        token_file: Option<PathBuf>,
    },
    Action {
        #[arg(value_enum)]
        kind: RewardWrite,
        file: PathBuf,
        #[arg(long, required_unless_present = "dry_run")]
        token_file: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub enum RewardPart {
    LotteryMeta,
    LotteryFeed,
    Treasures,
    Boxes,
    BoxSignParams,
    Job,
    Jobs,
    DrawEntries,
    Ledger,
    LotteryHistory,
    Pfps,
    PointsSummary,
    PointsWeekList,
    PointsWeekInfo,
    VolumeWeights,
    CybereatorConfig,
    CybereatorProfile,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum RewardWrite {
    OpenTreasure,
    OpenBox,
    MergeBox,
}

pub async fn rewards(config: NetworkConfig, command: Rewards) -> Result<Value> {
    let client = RewardsClient::new(config.clone())?;
    match command {
        Rewards::Login {
            keystore,
            token_file,
        } => {
            if token_file.exists() {
                return Err(invalid("token file already exists"));
            }
            let signer = wallet::load(&keystore)?;
            let token = zeroize::Zeroizing::new(client.sign_in(&signer).await?);
            wallet::write_private(&token_file, token.as_bytes())?;
            Ok(json!({"owner":signer.address(),"token_file":token_file}))
        }
        Rewards::Query {
            kind,
            id,
            params,
            token_file,
        } => {
            let token = token_file.as_deref().map(load_token).transpose()?;
            let id = || id.as_deref().ok_or_else(|| invalid("provide --id"));
            let kind = match kind {
                RewardPart::LotteryMeta => RewardQuery::LotteryMeta,
                RewardPart::LotteryFeed => RewardQuery::LotteryFeed,
                RewardPart::Treasures => RewardQuery::Treasures,
                RewardPart::Boxes => RewardQuery::Boxes,
                RewardPart::BoxSignParams => RewardQuery::BoxSignParams,
                RewardPart::Job => RewardQuery::Job(id()?),
                RewardPart::Jobs => RewardQuery::Jobs,
                RewardPart::DrawEntries => RewardQuery::DrawEntries,
                RewardPart::Ledger => RewardQuery::Ledger,
                RewardPart::LotteryHistory => RewardQuery::LotteryHistory,
                RewardPart::Pfps => RewardQuery::Pfps,
                RewardPart::PointsSummary => RewardQuery::PointsSummary,
                RewardPart::PointsWeekList => RewardQuery::PointsWeekList,
                RewardPart::PointsWeekInfo => RewardQuery::PointsWeekInfo,
                RewardPart::VolumeWeights => RewardQuery::VolumeWeights,
                RewardPart::CybereatorConfig => RewardQuery::CybereatorConfig,
                RewardPart::CybereatorProfile => RewardQuery::CybereatorProfile(
                    id()?
                        .parse()
                        .map_err(|_| invalid("profile ID needs an integer"))?,
                ),
            };
            client
                .query(
                    kind,
                    &query(&params),
                    token.as_ref().map(|token| token.trim()),
                )
                .await
        }
        Rewards::Action {
            kind,
            file,
            token_file,
            dry_run,
        } => {
            let action = match kind {
                RewardWrite::OpenTreasure => RewardAction::OpenTreasure,
                RewardWrite::OpenBox => RewardAction::OpenBox,
                RewardWrite::MergeBox => RewardAction::MergeBox,
            };
            let body: Value = load(&file)?;
            if !body.is_object() {
                return Err(invalid("Rewards request must be a JSON object"));
            }
            if dry_run {
                return Ok(
                    json!({"status":"preview","network":config.network(),"path":action.path().join("/"),
                    "body_fields":body.as_object().expect("checked object").keys().collect::<Vec<_>>() }),
                );
            }
            let token = load_token(
                token_file
                    .as_deref()
                    .ok_or_else(|| invalid("provide --token-file"))?,
            )?;
            client.execute(action, &body, token.trim()).await
        }
    }
}

fn load_token(path: &Path) -> Result<zeroize::Zeroizing<String>> {
    let token = std::fs::read_to_string(path).map_err(|_| {
        Error::new(
            ErrorKind::MissingConfiguration,
            "cannot read Rewards token file",
        )
    })?;
    Ok(zeroize::Zeroizing::new(token))
}
