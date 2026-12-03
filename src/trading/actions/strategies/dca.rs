use super::{prepare as prepare_action, side};

use crate::trading::actions::orders::validation::{invalid, validate_account};
use crate::trading::actions::{kind::ActionKind, prepared::PreparedAction, validate_wire_decimal};
use crate::{Decimal, Market, Network, Result};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Dca {
    #[serde(rename = "accountID")]
    pub account_id: u64,
    #[serde(rename = "symbolID")]
    pub symbol_id: u64,
    pub side: u8,
    #[serde(serialize_with = "crate::trading::actions::decimal")]
    #[serde(deserialize_with = "crate::trading::actions::exact_decimal")]
    pub amount: Decimal,
    pub schedule: DcaSchedule,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::trading::actions::optional_decimal")]
    #[serde(
        default,
        deserialize_with = "crate::trading::actions::optional_exact_decimal"
    )]
    pub min_price: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::trading::actions::optional_decimal")]
    #[serde(
        default,
        deserialize_with = "crate::trading::actions::optional_exact_decimal"
    )]
    pub max_price: Option<Decimal>,
    pub randomize: bool,
    pub immediate: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DcaSchedule {
    pub kind: ScheduleKind,
    pub hour: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day: Option<u32>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScheduleKind {
    Interval,
    Daily,
    Weekly,
    Biweekly,
    Monthly,
}

impl DcaSchedule {
    fn validate(&self) -> Result<()> {
        let valid = match self.kind {
            ScheduleKind::Interval => self.day.is_none() && matches!(self.hour, 1 | 4 | 8 | 12),
            ScheduleKind::Daily => self.day.is_none() && self.hour <= 23,
            ScheduleKind::Weekly | ScheduleKind::Biweekly => {
                self.hour <= 23 && self.day.is_some_and(|day| (1..=7).contains(&day))
            }
            ScheduleKind::Monthly => {
                self.hour <= 23 && self.day.is_some_and(|day| (1..=31).contains(&day))
            }
        };
        if valid {
            Ok(())
        } else {
            Err(invalid("invalid UTC DCA schedule"))
        }
    }
}

pub(in crate::trading::actions) fn prepare(
    body: &Dca,
    network: Network,
    market: Market,
) -> Result<PreparedAction> {
    validate_account(body.symbol_id)?;
    side(body.side)?;
    validate_wire_decimal(body.amount, "amount")?;
    if let Some(min) = body.min_price {
        validate_wire_decimal(min, "minPrice")?;
    }
    if let Some(max) = body.max_price {
        validate_wire_decimal(max, "maxPrice")?;
    }
    body.schedule.validate()?;
    if body.amount < Decimal::from(10)
        || (body.randomize && matches!(body.schedule.kind, ScheduleKind::Interval))
        || [body.min_price, body.max_price]
            .into_iter()
            .flatten()
            .any(|n| n <= Decimal::ZERO)
        || body
            .min_price
            .zip(body.max_price)
            .is_some_and(|(min, max)| min > max)
    {
        return Err(invalid(
            "DCA needs at least 10 USDC, valid price bounds and randomization only for calendar schedules",
        ));
    }
    prepare_action(
        network,
        market,
        ActionKind::NewDcaOrder,
        body.account_id,
        body,
    )
}
