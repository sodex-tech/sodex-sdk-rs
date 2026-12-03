use super::{perps, prepare, validate_wire_decimal};

use crate::trading::actions::orders::validation::{invalid, validate_account};
use crate::trading::actions::{kind::ActionKind, prepared::PreparedAction};
use crate::{Decimal, Market, Network, Result};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Leverage {
    #[serde(rename = "accountID")]
    pub account_id: u64,
    #[serde(rename = "symbolID")]
    pub symbol_id: u64,
    pub leverage: u32,
    pub margin_mode: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Margin {
    #[serde(rename = "accountID")]
    pub account_id: u64,
    #[serde(rename = "symbolID")]
    pub symbol_id: u64,
    #[serde(serialize_with = "crate::trading::actions::decimal")]
    #[serde(deserialize_with = "crate::trading::actions::exact_decimal")]
    pub amount: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Collateral {
    #[serde(rename = "accountID")]
    pub account_id: u64,
    #[serde(rename = "coinID")]
    pub coin_id: u64,
    #[serde(serialize_with = "crate::trading::actions::decimal")]
    #[serde(deserialize_with = "crate::trading::actions::exact_decimal")]
    pub amount: Decimal,
}

pub(in crate::trading::actions) fn leverage(
    body: &Leverage,
    network: Network,
    market: Market,
) -> Result<PreparedAction> {
    perps(market)?;
    validate_account(body.symbol_id)?;
    if body.leverage == 0 || !matches!(body.margin_mode, 1 | 2) {
        return Err(invalid(
            "use positive leverage and marginMode 1 (isolated) or 2 (cross)",
        ));
    }
    prepare(
        network,
        market,
        ActionKind::UpdateLeverage,
        body.account_id,
        body,
    )
}

pub(in crate::trading::actions) fn margin(
    body: &Margin,
    network: Network,
    market: Market,
) -> Result<PreparedAction> {
    perps(market)?;
    validate_account(body.symbol_id)?;
    validate_wire_decimal(body.amount, "amount")?;
    if body.amount.is_zero() {
        return Err(invalid("margin adjustment must be nonzero"));
    }
    prepare(
        network,
        market,
        ActionKind::UpdateMargin,
        body.account_id,
        body,
    )
}

pub(in crate::trading::actions) fn collateral(
    body: &Collateral,
    network: Network,
    market: Market,
) -> Result<PreparedAction> {
    perps(market)?;
    if body.coin_id == 0 {
        return Err(invalid("collateral coinID must be positive"));
    }
    if network != Network::Testnet {
        return Err(crate::Error::new(
            crate::ErrorKind::UnsupportedNetwork,
            "collateral adjustment is only documented on testnet",
        ));
    }
    validate_wire_decimal(body.amount, "amount")?;
    if body.amount.is_zero() {
        return Err(invalid("collateral adjustment must be nonzero"));
    }
    prepare(
        network,
        market,
        ActionKind::UpdateCollateral,
        body.account_id,
        body,
    )
}
