use super::{prepare as prepare_action, side};

use crate::{
    Decimal, Market, Network, Result,
    trading::actions::{
        kind::ActionKind,
        opt_decimal,
        orders::validation::{invalid, positive_decimal, validate_symbol_id},
        prepared::PreparedAction,
        validate_wire_decimal,
    },
};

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
    #[serde(skip_serializing_if = "Option::is_none")]
    /// Price condition checked for each scheduled slice. See [`TwapTrigger`].
    pub trigger: Option<TwapTrigger>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_decimal")]
    pub limit_price: Option<Decimal>,
}

/// Price condition evaluated on each scheduled TWAP slice using the Spot
/// midpoint or Perps mark price. The comparison is strict. Slices that fail it
/// are skipped, and the TWAP duration window stays fixed.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TwapTrigger {
    /// Trigger price in quote currency per unit of the base asset.
    #[serde(
        rename = "p",
        serialize_with = "crate::trading::actions::decimal",
        deserialize_with = "crate::trading::actions::exact_decimal"
    )]
    pub price: Decimal,
    /// Require `>` when true and `<` when false. Equality skips the slice.
    #[serde(rename = "a")]
    pub above: bool,
}

impl TwapTrigger {
    pub fn above(price: Decimal) -> Self {
        Self { price, above: true }
    }

    pub fn below(price: Decimal) -> Self {
        Self {
            price,
            above: false,
        }
    }
}

pub(in crate::trading::actions) fn prepare(
    body: &Twap,
    network: Network,
    market: Market,
) -> Result<PreparedAction> {
    validate_symbol_id(body.symbol_id)?;
    side(body.side)?;
    validate_wire_decimal(body.quantity, "quantity")?;
    // Nova accepts TWAP durations from five minutes through seven days.
    if body.quantity <= Decimal::ZERO
        || !(5..=10080).contains(&body.minutes)
        || (market == Market::Perps) != body.reduce_only.is_some()
    {
        return Err(invalid(
            "TWAP needs positive quantity, 5–10080 minutes and reduceOnly only for perps",
        ));
    }
    if let Some(trigger) = body.trigger {
        positive_decimal(trigger.price, "trigger price")?;
    }
    if let Some(price) = body.limit_price {
        positive_decimal(price, "limitPrice")?;
    }
    prepare_action(
        network,
        market,
        ActionKind::NewTwapOrder,
        body.account_id,
        body,
    )
}
