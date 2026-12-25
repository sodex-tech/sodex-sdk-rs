use super::{
    kind::ActionKind,
    orders::validation::{invalid, validate_symbol_id},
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
    validate_symbol_id(body.symbol_id)?;
    if body.order_id == 0 {
        return Err(invalid("orderID must be positive"));
    }
    prepare(network, market, kind, body.account_id, body)
}

fn side(side: u8) -> Result<()> {
    if matches!(side, 1 | 2) {
        Ok(())
    } else {
        Err(invalid("side must be 1 (buy) or 2 (sell)"))
    }
}
