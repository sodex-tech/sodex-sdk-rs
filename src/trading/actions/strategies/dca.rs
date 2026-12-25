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
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_decimal")]
    pub min_price: Option<Decimal>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_decimal")]
    pub max_price: Option<Decimal>,
    pub randomize: bool,
    pub immediate: bool,
    /// Expiry in Unix milliseconds. Omit or use zero for no expiry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<u64>,
}

/// Fields to change on a DCA order. Omitted fields retain their current values.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DcaChanges {
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_decimal")]
    pub amount: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schedule: Option<DcaSchedule>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_decimal")]
    pub min_price: Option<Decimal>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_decimal")]
    pub max_price: Option<Decimal>,
    /// New expiry in Unix milliseconds. Use zero to clear the expiry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub randomize: Option<bool>,
}

impl DcaChanges {
    pub(in crate::trading::actions) fn validate(&self) -> Result<()> {
        if self.amount.is_none()
            && self.schedule.is_none()
            && self.min_price.is_none()
            && self.max_price.is_none()
            && self.expires_at.is_none()
            && self.randomize.is_none()
        {
            return Err(invalid("provide at least one DCA change"));
        }
        if let Some(amount) = self.amount {
            validate_amount(amount)?;
        }
        if let Some(schedule) = &self.schedule {
            schedule.validate(self.randomize.unwrap_or(false))?;
        }
        validate_prices(self.min_price, self.max_price)
    }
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
    pub fn interval(hours: u32) -> Self {
        Self {
            kind: ScheduleKind::Interval,
            hour: hours,
            day: None,
        }
    }

    pub fn daily(hour: u32) -> Self {
        Self {
            kind: ScheduleKind::Daily,
            hour,
            day: None,
        }
    }

    pub fn weekly(day: u32, hour: u32) -> Self {
        Self {
            kind: ScheduleKind::Weekly,
            hour,
            day: Some(day),
        }
    }

    pub fn biweekly(day: u32, hour: u32) -> Self {
        Self {
            kind: ScheduleKind::Biweekly,
            hour,
            day: Some(day),
        }
    }

    pub fn monthly(day: u32, hour: u32) -> Self {
        Self {
            kind: ScheduleKind::Monthly,
            hour,
            day: Some(day),
        }
    }

    fn validate(&self, randomize: bool) -> Result<()> {
        if randomize && matches!(self.kind, ScheduleKind::Interval) {
            return Err(invalid("DCA randomization requires a calendar schedule"));
        }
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
    validate_symbol_id(body.symbol_id)?;
    side(body.side)?;
    validate_amount(body.amount)?;
    validate_prices(body.min_price, body.max_price)?;
    body.schedule.validate(body.randomize)?;
    prepare_action(
        network,
        market,
        ActionKind::NewDcaOrder,
        body.account_id,
        body,
    )
}

fn validate_amount(amount: Decimal) -> Result<()> {
    validate_wire_decimal(amount, "amount")?;
    // Gateway-RS enforces the 10 USDC minimum on both DCA creation and modification.
    if amount < Decimal::from(10) {
        return Err(invalid("DCA needs at least 10 USDC"));
    }
    Ok(())
}

fn validate_prices(min: Option<Decimal>, max: Option<Decimal>) -> Result<()> {
    for (field, price) in [("minPrice", min), ("maxPrice", max)] {
        if let Some(price) = price {
            positive_decimal(price, field)?;
        }
    }
    if min.zip(max).is_some_and(|(min, max)| min > max) {
        return Err(invalid("DCA minimum price exceeds maximum price"));
    }
    Ok(())
}
