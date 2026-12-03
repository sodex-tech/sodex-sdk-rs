use super::{prepare as prepare_action, side};

use crate::trading::actions::orders::validation::{invalid, validate_account};
use crate::trading::actions::{kind::ActionKind, prepared::PreparedAction, validate_wire_decimal};
use crate::{Decimal, Market, Network, Result};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Twap {
    #[serde(rename = "accountID")]
    pub account_id: u64,
    #[serde(rename = "symbolID")]
    pub symbol_id: u64,
    pub side: u8,
    #[serde(serialize_with = "crate::trading::actions::decimal")]
    #[serde(deserialize_with = "crate::trading::actions::exact_decimal")]
    pub quantity: Decimal,
    pub minutes: u64,
    pub randomize: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reduce_only: Option<bool>,
}

pub(in crate::trading::actions) fn prepare(
    body: &Twap,
    network: Network,
    market: Market,
) -> Result<PreparedAction> {
    validate_account(body.symbol_id)?;
    side(body.side)?;
    validate_wire_decimal(body.quantity, "quantity")?;
    if body.quantity <= Decimal::ZERO
        || !(5..=1440).contains(&body.minutes)
        || (market == Market::Perps) != body.reduce_only.is_some()
    {
        return Err(invalid(
            "TWAP needs positive quantity, 5–1440 minutes and reduceOnly only for perps",
        ));
    }
    prepare_action(
        network,
        market,
        ActionKind::NewTwapOrder,
        body.account_id,
        body,
    )
}
