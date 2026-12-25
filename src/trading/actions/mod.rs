use crate::{Decimal, Market, Network, Result};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;
use std::fmt::Write as _;

pub(super) mod authorization;
pub(super) mod kind;
pub(super) mod orders;
pub(super) mod prepared;
mod risk;
mod strategies;
pub(super) mod transfer;

use self::{
    kind::ActionKind,
    orders::validation::{invalid, validate_account},
    prepared::PreparedAction,
};
pub use orders::{
    amend::{
        DcaModification, ModifyOrders, ModifyStop, ReplaceOrders, Replacement, StopChanges,
        StopModification,
    },
    batch::prepare_batch,
    cancel::ScheduleCancel,
};
pub use risk::{Collateral, Credit, Leverage, Margin};
pub use strategies::{
    StrategyCancel,
    dca::{Dca, DcaChanges, DcaSchedule, ScheduleKind},
    twap::{Twap, TwapTrigger},
};

#[cfg(feature = "http")]
pub use strategies::{DcaParams, TwapParams};

#[derive(Debug, Clone)]
pub enum AdvancedAction {
    Replace(ReplaceOrders),
    ModifyStop(ModifyStop),
    ModifyStops(ModifyOrders<StopModification>),
    ModifyDcas(ModifyOrders<DcaModification>),
    ScheduleCancel(ScheduleCancel),
    Leverage(Leverage),
    Margin(Margin),
    Collateral(Collateral),
    Credit(Credit),
    StartTwap(Twap),
    CancelTwap(StrategyCancel),
    StartDca(Dca),
    CancelDca(StrategyCancel),
}

impl AdvancedAction {
    pub fn prepare(&self, network: Network, market: Market) -> Result<PreparedAction> {
        match self {
            Self::Replace(body) => orders::amend::replace(body, network, market),
            Self::ModifyStop(body) => orders::amend::modify_stop(body, network, market),
            Self::ModifyStops(body) => orders::amend::modify_stops(body, network, market),
            Self::ModifyDcas(body) => orders::amend::modify_dcas(body, network, market),
            Self::ScheduleCancel(body) => orders::cancel::schedule_cancel(body, network, market),
            Self::Leverage(body) => risk::leverage(body, network, market),
            Self::Margin(body) => risk::margin(body, network, market),
            Self::Collateral(body) => risk::collateral(body, network, market),
            Self::Credit(body) => risk::credit(body, network, market),
            Self::StartTwap(body) => strategies::twap::prepare(body, network, market),
            Self::StartDca(body) => strategies::dca::prepare(body, network, market),
            Self::CancelTwap(body) => strategies::cancel(
                body,
                ActionKind::CancelTwapOrder(body.order_id),
                network,
                market,
            ),
            Self::CancelDca(body) => strategies::cancel(
                body,
                ActionKind::CancelDcaOrder(body.order_id),
                network,
                market,
            ),
        }
    }
}

fn prepare(
    network: Network,
    market: Market,
    action: ActionKind,
    account: u64,
    body: &impl Serialize,
) -> Result<PreparedAction> {
    validate_account(account)?;
    let fields = serde_json::to_value(body).map_err(|e| invalid(e.to_string()))?;
    let reference = match &action {
        ActionKind::ModifyOrder(target) => target.value(),
        ActionKind::ModifyStops(targets) | ActionKind::ModifyDcas(targets) => {
            batch_reference(targets)
        }
        ActionKind::CancelDcaOrder(id) | ActionKind::CancelTwapOrder(id) => id.to_string(),
        _ => format!("{}:{account}", action.name()),
    };
    PreparedAction::new(
        network,
        market,
        action,
        body,
        json!({"account_id":account,"parameters":fields,"reference":reference}),
        reference,
    )
}

pub(super) fn batch_reference(targets: &[orders::cancel::OrderReference]) -> String {
    let mut reference = String::new();
    for (index, target) in targets.iter().enumerate() {
        if index != 0 {
            reference.push(',');
        }
        write!(reference, "{target}").expect("writing to a String is infallible");
    }
    reference
}

fn perps(market: Market) -> Result<()> {
    if market == Market::Perps {
        Ok(())
    } else {
        Err(invalid("this action requires perpetual futures"))
    }
}

fn validate_wire_decimal(value: Decimal, field: &str) -> Result<()> {
    let normalized = value.normalize();
    if normalized.scale() > 18
        || normalized.trunc().abs() > Decimal::from(1_000_000_000_000_000_000i64)
    {
        return Err(invalid(format!(
            "{field} exceeds gateway decimal bounds (18 fractional digits, absolute integer part at most 10^18)"
        )));
    }
    Ok(())
}

// Signing uses normalized decimal strings.
fn decimal<S: serde::Serializer>(
    value: &crate::Decimal,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    serializer.collect_str(&value.normalize())
}

/// Capture the original decimal text from a signing request, including JSON numbers.
#[derive(Deserialize)]
#[serde(untagged)]
enum DecimalInput {
    Text(String),
    Number(serde_json::Number),
}

impl DecimalInput {
    fn exact<E: serde::de::Error>(self) -> std::result::Result<crate::Decimal, E> {
        let text = match &self {
            Self::Text(s) => s.trim(),
            Self::Number(n) => n.as_str(),
        };
        crate::Decimal::from_str_exact(text).map_err(E::custom)
    }
}

fn exact_decimal<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<crate::Decimal, D::Error> {
    DecimalInput::deserialize(d)?.exact()
}

mod opt_decimal {
    use super::{Decimal, DecimalInput, decimal};

    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(
        value: &Option<Decimal>,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        match value {
            Some(value) => decimal(value, serializer),
            None => serializer.serialize_none(),
        }
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        d: D,
    ) -> std::result::Result<Option<Decimal>, D::Error> {
        Option::<DecimalInput>::deserialize(d)?
            .map(DecimalInput::exact)
            .transpose()
    }
}
