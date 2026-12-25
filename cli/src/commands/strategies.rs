use super::{
    invalid, load,
    orders::{Write, submit_or_preview},
};

use clap::{Subcommand, ValueEnum};
use serde::Deserialize;
use serde_json::Value;
use sodex_sdk::{
    Market, Result,
    trading::{
        MAX_BATCH_SIZE, TradingClient,
        advanced::{AdvancedAction, prepare_batch},
        signing::{
            CancelRequest, OrderReference, OrderRequest, PerpsBracketRequest, PerpsStopRequest,
        },
    },
};
use std::path::PathBuf;

#[derive(Subcommand)]
pub enum Advanced {
    /// Place a Perps stop for an entry or an existing position.
    PlaceStop {
        symbol: String,
        file: PathBuf,
        #[command(flatten)]
        auth: Write,
    },
    /// Place a Perps entry and its attached stop-loss or take-profit orders.
    PlaceBracket {
        symbol: String,
        file: PathBuf,
        #[command(flatten)]
        auth: Write,
    },
    /// Place an ordered JSON list of symbol and request pairs.
    BatchPlace {
        file: PathBuf,
        #[command(flatten)]
        auth: Write,
    },
    /// Cancel an ordered JSON list of order references.
    BatchCancel {
        file: PathBuf,
        #[command(flatten)]
        auth: Write,
    },
    /// Submit a documented advanced action from a JSON request file.
    Action {
        #[arg(value_enum)]
        kind: Action,
        file: PathBuf,
        #[command(flatten)]
        auth: Write,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Action {
    Replace,
    ModifyStop,
    ModifyStops,
    ModifyDcas,
    ScheduleCancel,
    Leverage,
    Margin,
    Collateral,
    Credit,
    StartTwap,
    CancelTwap,
    StartDca,
    CancelDca,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Placement {
    symbol: String,
    request: OrderRequest,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancellation {
    symbol: String,
    account_id: u64,
    cancel_id: Option<String>,
    order_id: Option<u64>,
    client_id: Option<String>,
}

pub async fn run(client: &TradingClient, market: Market, command: Advanced) -> Result<Value> {
    let network = client.config().network();
    let (action, auth) = match command {
        Advanced::PlaceStop { symbol, file, auth } => {
            require_perps(market)?;
            let request: PerpsStopRequest = load(&file)?;
            let symbol = client.resolve_symbol(market, &symbol).await?;
            (request.prepare(network, &symbol)?, auth)
        }
        Advanced::PlaceBracket { symbol, file, auth } => {
            require_perps(market)?;
            let request: PerpsBracketRequest = load(&file)?;
            let symbol = client.resolve_symbol(market, &symbol).await?;
            (request.prepare(network, &symbol)?, auth)
        }
        Advanced::BatchPlace { file, auth } => {
            let entries: Vec<Placement> = load(&file)?;
            batch_size(entries.len())?;
            let symbols = client.symbols(market).await?;
            let actions = entries
                .iter()
                .map(|entry| {
                    entry
                        .request
                        .prepare(network, market, symbol(&symbols, &entry.symbol)?)
                })
                .collect::<Result<Vec<_>>>()?;
            (prepare_batch(&actions)?, auth)
        }
        Advanced::BatchCancel { file, auth } => {
            let entries: Vec<Cancellation> = load(&file)?;
            batch_size(entries.len())?;
            let symbols = client.symbols(market).await?;
            let actions = entries
                .into_iter()
                .map(|entry| {
                    let target = match (entry.order_id, entry.client_id) {
                        (Some(id), None) => OrderReference::Id(id),
                        (None, Some(id)) => OrderReference::ClientId(id),
                        _ => return Err(invalid("provide either order_id or client_id")),
                    };
                    let request = CancelRequest {
                        account_id: entry.account_id,
                        cancel_id: entry.cancel_id,
                        target,
                    };
                    request.prepare(network, market, symbol(&symbols, &entry.symbol)?)
                })
                .collect::<Result<Vec<_>>>()?;
            (prepare_batch(&actions)?, auth)
        }
        Advanced::Action { kind, file, auth } => {
            let request = match kind {
                Action::Replace => AdvancedAction::Replace(load(&file)?),
                Action::ModifyStop => AdvancedAction::ModifyStop(load(&file)?),
                Action::ModifyStops => AdvancedAction::ModifyStops(load(&file)?),
                Action::ModifyDcas => AdvancedAction::ModifyDcas(load(&file)?),
                Action::ScheduleCancel => AdvancedAction::ScheduleCancel(load(&file)?),
                Action::Leverage => AdvancedAction::Leverage(load(&file)?),
                Action::Collateral => AdvancedAction::Collateral(load(&file)?),
                Action::Credit => AdvancedAction::Credit(load(&file)?),
                Action::Margin => AdvancedAction::Margin(load(&file)?),
                Action::StartTwap => AdvancedAction::StartTwap(load(&file)?),
                Action::CancelTwap => AdvancedAction::CancelTwap(load(&file)?),
                Action::StartDca => AdvancedAction::StartDca(load(&file)?),
                Action::CancelDca => AdvancedAction::CancelDca(load(&file)?),
            };
            (request.prepare(network, market)?, auth)
        }
    };
    submit_or_preview(client, &action, auth).await
}

fn require_perps(market: Market) -> Result<()> {
    if market == Market::Perps {
        Ok(())
    } else {
        Err(invalid("stop and bracket orders require perpetual futures"))
    }
}

fn symbol<'a>(
    symbols: &'a [sodex_sdk::trading::types::Symbol],
    name: &str,
) -> Result<&'a sodex_sdk::trading::types::Symbol> {
    symbols
        .iter()
        .find(|symbol| symbol.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| invalid(format!("unknown symbol {name}")))
}

fn batch_size(count: usize) -> Result<()> {
    if (1..=MAX_BATCH_SIZE).contains(&count) {
        Ok(())
    } else {
        Err(invalid(format!(
            "batch must contain 1–{MAX_BATCH_SIZE} entries"
        )))
    }
}
