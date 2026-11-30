use super::{
    batch::{check_batch_size, unique},
    validation::validate_identifier,
};

use crate::trading::actions::orders::validation::{invalid, validate_account};
use crate::trading::actions::{kind::ActionKind, prepared::PreparedAction};
use crate::trading::actions::{perps, prepare};
use crate::{Decimal, Market, Network, Result};

use serde::{Deserialize, Serialize};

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
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::trading::actions::optional_decimal")]
    pub price: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::trading::actions::optional_decimal")]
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
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::trading::actions::optional_decimal")]
    pub price: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::trading::actions::optional_decimal")]
    pub quantity: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::trading::actions::optional_decimal")]
    pub stop_price: Option<Decimal>,
}

pub(in crate::trading::actions) fn replace(
    body: &ReplaceOrders,
    network: Network,
    market: Market,
) -> Result<PreparedAction> {
    check_batch_size(body.orders.len())?;
    let mut references = Vec::with_capacity(body.orders.len());
    for order in &body.orders {
        validate_account(order.symbol_id)?;
        validate_identifier(&order.cl_ord_id)?;
        target(order.orig_order_id, order.orig_cl_ord_id.as_deref())?;
        changes(&[order.price, order.quantity])?;
        references.push(order.cl_ord_id.clone());
    }
    unique(&references)?;
    prepare(
        network,
        market,
        ActionKind::ReplaceOrder,
        body.account_id,
        body,
        None,
    )
    .map(|action| action.with_batch(references))
}

pub(in crate::trading::actions) fn modify_stop(
    body: &ModifyStop,
    network: Network,
    market: Market,
) -> Result<PreparedAction> {
    perps(market)?;
    validate_account(body.symbol_id)?;
    let reference = target(body.order_id, body.cl_ord_id.as_deref())?;
    changes(&[body.price, body.quantity, body.stop_price])?;
    prepare(
        network,
        market,
        ActionKind::ModifyOrder,
        body.account_id,
        body,
        Some(reference),
    )
}

fn target(order_id: Option<u64>, client_id: Option<&str>) -> Result<String> {
    match (order_id, client_id) {
        (Some(id), None) if id > 0 => Ok(id.to_string()),
        (None, Some(id)) => {
            validate_identifier(id)?;
            Ok(id.to_owned())
        }
        _ => Err(invalid(
            "provide exactly one positive order ID or client ID",
        )),
    }
}

fn changes(fields: &[Option<Decimal>]) -> Result<()> {
    if fields.iter().all(Option::is_none) || fields.iter().flatten().any(|n| *n <= Decimal::ZERO) {
        return Err(invalid(
            "provide at least one change and use positive decimal values",
        ));
    }
    Ok(())
}
