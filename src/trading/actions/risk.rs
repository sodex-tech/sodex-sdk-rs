use super::{perps, prepare, validate_wire_decimal};

use crate::trading::actions::orders::validation::{invalid, validate_symbol_id};
use crate::trading::actions::{kind::ActionKind, prepared::PreparedAction};
use crate::{Decimal, Market, Network, Result};

#[cfg(feature = "http")]
use crate::trading::instrument::Instrument;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Leverage {
    #[serde(rename = "accountID")]
    pub account_id: u64,
    #[serde(rename = "symbolID")]
    pub symbol_id: u64,
    /// Leverage multiplier.
    pub leverage: u32,
    /// Margin mode code, 1 for isolated or 2 for cross.
    pub margin_mode: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Margin {
    #[serde(rename = "accountID")]
    pub account_id: u64,
    #[serde(rename = "symbolID")]
    pub symbol_id: u64,
    /// Isolated margin adjustment in USDC. Positive adds margin, negative removes it.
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
    /// Cross-margin collateral adjustment in units of the coin. Positive adds collateral, negative releases it.
    #[serde(serialize_with = "crate::trading::actions::decimal")]
    #[serde(deserialize_with = "crate::trading::actions::exact_decimal")]
    pub amount: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Credit {
    #[serde(rename = "accountID")]
    pub account_id: u64,
    /// Adjustment in USDC. Positive mints credit, negative burns it.
    #[serde(serialize_with = "crate::trading::actions::decimal")]
    #[serde(deserialize_with = "crate::trading::actions::exact_decimal")]
    pub amount: Decimal,
}

#[cfg(feature = "http")]
impl Leverage {
    pub(in crate::trading) fn prepare_for_instrument(
        account_id: u64,
        instrument: &Instrument,
        multiplier: u32,
        margin_mode: u8,
    ) -> Result<PreparedAction> {
        let symbol = instrument.symbol();
        if let Some(max) = symbol.max_leverage
            && multiplier > max
        {
            return Err(invalid(format!("leverage exceeds market maximum {max}")));
        }
        leverage(
            &Self {
                account_id,
                symbol_id: symbol.id,
                leverage: multiplier,
                margin_mode,
            },
            instrument.network(),
            instrument.market(),
        )
    }
}

pub(in crate::trading::actions) fn credit(
    body: &Credit,
    network: Network,
    market: Market,
) -> Result<PreparedAction> {
    perps(market)?;
    validate_wire_decimal(body.amount, "amount")?;
    if body.amount.is_zero() {
        return Err(invalid("credit adjustment must be nonzero"));
    }
    prepare(
        network,
        market,
        ActionKind::UpdateCredit,
        body.account_id,
        body,
    )
}

pub(in crate::trading::actions) fn leverage(
    body: &Leverage,
    network: Network,
    market: Market,
) -> Result<PreparedAction> {
    perps(market)?;
    validate_symbol_id(body.symbol_id)?;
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
    validate_symbol_id(body.symbol_id)?;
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
