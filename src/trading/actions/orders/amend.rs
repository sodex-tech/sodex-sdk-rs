use super::{
    batch::{check_batch_size, unique},
    cancel::OrderReference,
    validation::{invalid, positive_decimal, validate_identifier, validate_symbol_id},
};

use crate::{
    Decimal, Market, Network, Result,
    trading::actions::{
        DcaChanges, kind::ActionKind, opt_decimal, perps, prepare, prepared::PreparedAction,
    },
};

use serde::{Deserialize, Deserializer, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReplaceOrders {
    #[serde(rename = "accountID")]
    pub account_id: u64,
    pub orders: Vec<Replacement>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Replacement {
    #[serde(rename = "symbolID")]
    pub symbol_id: u64,
    #[serde(rename = "clOrdID")]
    pub cl_ord_id: String,
    #[serde(rename = "origOrderID")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orig_order_id: Option<u64>,
    #[serde(rename = "origClOrdID")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orig_cl_ord_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_decimal")]
    pub price: Option<Decimal>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_decimal")]
    pub quantity: Option<Decimal>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModifyStop {
    #[serde(rename = "accountID")]
    pub account_id: u64,
    #[serde(rename = "symbolID")]
    pub symbol_id: u64,
    #[serde(rename = "orderID")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order_id: Option<u64>,
    #[serde(rename = "clOrdID")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cl_ord_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_decimal")]
    pub price: Option<Decimal>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_decimal")]
    pub quantity: Option<Decimal>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_decimal")]
    pub stop_price: Option<Decimal>,
}

/// Fields to change on a stop order. Omitted fields retain their current values.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StopChanges {
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_decimal")]
    pub price: Option<Decimal>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_decimal")]
    pub quantity: Option<Decimal>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_decimal")]
    pub stop_price: Option<Decimal>,
}

/// Modifications sent for one account. Each order can succeed or fail independently.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModifyOrders<T> {
    #[serde(rename = "accountID")]
    pub account_id: u64,
    pub orders: Vec<T>,
}

/// A patch for one perpetual stop order, identified by its exchange or client ID.
#[derive(Debug, Clone, Serialize)]
pub struct StopModification {
    #[serde(rename = "symbolID")]
    pub symbol_id: u64,
    #[serde(flatten)]
    pub target: OrderReference,
    pub stop: StopChanges,
}

impl<'de> Deserialize<'de> for StopModification {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            #[serde(rename = "symbolID")]
            symbol_id: u64,
            #[serde(rename = "orderID")]
            order_id: Option<u64>,
            #[serde(rename = "clOrdID")]
            cl_ord_id: Option<String>,
            stop: StopChanges,
        }

        let wire = Wire::deserialize(deserializer)?;
        let target = match (wire.order_id, wire.cl_ord_id) {
            (Some(id), None) => OrderReference::Id(id),
            (None, Some(id)) => OrderReference::ClientId(id),
            _ => {
                return Err(serde::de::Error::custom(
                    "provide exactly one orderID or clOrdID",
                ));
            }
        };
        Ok(Self {
            symbol_id: wire.symbol_id,
            target,
            stop: wire.stop,
        })
    }
}

/// A patch for one DCA schedule, identified by its exchange order ID.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DcaModification {
    #[serde(rename = "symbolID")]
    pub symbol_id: u64,
    #[serde(rename = "orderID")]
    pub order_id: u64,
    pub dca: DcaChanges,
}

pub(in crate::trading::actions) fn modify_stops(
    body: &ModifyOrders<StopModification>,
    network: Network,
    market: Market,
) -> Result<PreparedAction> {
    perps(market)?;
    prepare_modifications(body, network, market, ActionKind::ModifyStops, |order| {
        validate_symbol_id(order.symbol_id)?;
        order.target.validate()?;
        changes(&[
            ("price", order.stop.price),
            ("quantity", order.stop.quantity),
            ("stopPrice", order.stop.stop_price),
        ])?;
        Ok(order.target.clone())
    })
}

pub(in crate::trading::actions) fn modify_dcas(
    body: &ModifyOrders<DcaModification>,
    network: Network,
    market: Market,
) -> Result<PreparedAction> {
    prepare_modifications(body, network, market, ActionKind::ModifyDcas, |order| {
        validate_symbol_id(order.symbol_id)?;
        let target = OrderReference::Id(order.order_id);
        target.validate()?;
        order.dca.validate()?;
        Ok(target)
    })
}

fn prepare_modifications<T: Serialize>(
    body: &ModifyOrders<T>,
    network: Network,
    market: Market,
    kind: impl FnOnce(Vec<OrderReference>) -> ActionKind,
    validate: impl FnMut(&T) -> Result<OrderReference>,
) -> Result<PreparedAction> {
    check_batch_size(body.orders.len())?;
    let targets = body.orders.iter().map(validate).collect::<Result<_>>()?;
    prepare(network, market, kind(targets), body.account_id, body)
}

pub(in crate::trading::actions) fn replace(
    body: &ReplaceOrders,
    network: Network,
    market: Market,
) -> Result<PreparedAction> {
    check_batch_size(body.orders.len())?;
    let mut references = Vec::with_capacity(body.orders.len());
    for order in &body.orders {
        validate_symbol_id(order.symbol_id)?;
        validate_identifier(&order.cl_ord_id)?;
        target(order.orig_order_id, order.orig_cl_ord_id.as_deref())?;
        changes(&[("price", order.price), ("quantity", order.quantity)])?;
        references.push(order.cl_ord_id.clone());
    }
    unique(&references)?;
    prepare(
        network,
        market,
        ActionKind::ReplaceOrder,
        body.account_id,
        body,
    )
    .map(|action| action.with_batch(references))
}

pub(in crate::trading::actions) fn modify_stop(
    body: &ModifyStop,
    network: Network,
    market: Market,
) -> Result<PreparedAction> {
    perps(market)?;
    validate_symbol_id(body.symbol_id)?;
    let target = target(body.order_id, body.cl_ord_id.as_deref())?;
    changes(&[
        ("price", body.price),
        ("quantity", body.quantity),
        ("stopPrice", body.stop_price),
    ])?;
    prepare(
        network,
        market,
        ActionKind::ModifyOrder(target),
        body.account_id,
        body,
    )
}

fn target(order_id: Option<u64>, client_id: Option<&str>) -> Result<OrderReference> {
    match (order_id, client_id) {
        (Some(id), None) if id > 0 => Ok(OrderReference::Id(id)),
        (None, Some(id)) => {
            validate_identifier(id)?;
            Ok(OrderReference::client_id(id))
        }
        _ => Err(invalid(
            "provide exactly one positive order ID or client ID",
        )),
    }
}

fn changes(fields: &[(&str, Option<Decimal>)]) -> Result<()> {
    if fields.iter().all(|(_, value)| value.is_none()) {
        return Err(invalid(
            "provide at least one change and use positive decimal values",
        ));
    }
    for &(field, value) in fields {
        if let Some(value) = value {
            positive_decimal(value, field)?;
        }
    }
    Ok(())
}
