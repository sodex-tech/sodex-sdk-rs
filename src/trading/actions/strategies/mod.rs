use super::{
    kind::ActionKind,
    orders::validation::{invalid, validate_account},
    prepare,
    prepared::PreparedAction,
};

use crate::{Market, Network, Result};

use serde::{Deserialize, Serialize};

pub(super) mod dca;
pub(super) mod twap;

#[cfg(feature = "http")]
mod entry;

#[cfg(feature = "http")]
pub use entry::{DcaParams, TwapParams};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StrategyCancel {
    #[serde(rename = "accountID")]
    pub account_id: u64,
    #[serde(rename = "symbolID")]
    pub symbol_id: u64,
    #[serde(rename = "orderID")]
    pub order_id: u64,
}

pub(super) fn cancel(
    body: &StrategyCancel,
    kind: ActionKind,
    network: Network,
    market: Market,
) -> Result<PreparedAction> {
    validate_account(body.symbol_id)?;
    validate_account(body.order_id)?;
    prepare(
        network,
        market,
        kind,
        body.account_id,
        body,
        Some(body.order_id.to_string()),
    )
}

fn side(side: u8) -> Result<()> {
    if matches!(side, 1 | 2) {
        Ok(())
    } else {
        Err(invalid("side must be 1 (buy) or 2 (sell)"))
    }
}
