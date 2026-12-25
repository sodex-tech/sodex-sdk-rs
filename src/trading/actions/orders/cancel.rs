use super::{
    batch::OrderBody,
    validation::{invalid, validate_account, validate_identifier, validate_symbol_id},
};

use crate::trading::actions::{kind::ActionKind, prepare};
use crate::trading::{actions::prepared::PreparedAction, models::rest::market::OrderRules};
use crate::{Market, Network, Result};

use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fmt;

#[derive(Debug, Clone, Serialize)]
pub enum OrderReference {
    #[serde(rename = "orderID")]
    Id(u64),
    #[serde(rename = "clOrdID")]
    ClientId(String),
}

impl fmt::Display for OrderReference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Id(id) => id.fmt(f),
            Self::ClientId(id) => f.write_str(id),
        }
    }
}

impl OrderReference {
    pub fn client_id(id: impl Into<String>) -> Self {
        Self::ClientId(id.into())
    }

    #[cfg(feature = "http")]
    pub(in crate::trading) fn parts(self) -> (Option<u64>, Option<String>) {
        match self {
            Self::Id(id) => (Some(id), None),
            Self::ClientId(id) => (None, Some(id)),
        }
    }

    pub fn value(&self) -> String {
        self.to_string()
    }

    /// Check that the reference identifies an order before starting a lookup.
    pub fn validate_lookup(&self) -> Result<()> {
        match self {
            Self::Id(0) => Err(invalid("order ID must be positive")),
            Self::ClientId(id) if id.trim().is_empty() => Err(invalid("client order ID is empty")),
            _ => Ok(()),
        }
    }

    pub(super) fn validate(&self) -> Result<()> {
        match self {
            Self::Id(0) => Err(invalid("order ID must be positive")),
            Self::Id(_) => Ok(()),
            Self::ClientId(id) => validate_identifier(id),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CancelRequest {
    pub account_id: u64,
    /// Unique ID for the Spot cancel request.
    pub cancel_id: Option<String>,
    pub target: OrderReference,
}

impl CancelRequest {
    pub fn prepare<'a>(
        &self,
        network: Network,
        market: Market,
        symbol: impl Into<OrderRules<'a>>,
    ) -> Result<PreparedAction> {
        let symbol = &symbol.into();
        symbol.check_market(market)?;
        validate_account(self.account_id)?;
        validate_symbol_id(symbol.id)?;
        self.target.validate()?;
        let (order_id, original) = match &self.target {
            OrderReference::Id(id) => (Some(*id), None),
            OrderReference::ClientId(id) => (None, Some(id.as_str())),
        };
        let mut preview = json!({
            "account_id": self.account_id, "symbol": symbol.name, "symbol_id": symbol.id,
            "order_id": order_id, "target_client_order_id": original
        });
        let reference = self.target.value();
        match market {
            Market::Spot => {
                let cancel_id = self
                    .cancel_id
                    .as_deref()
                    .ok_or_else(|| invalid("Spot cancellation requires a unique cancel ID"))?;
                validate_identifier(cancel_id)?;
                preview["cancel_id"] = json!(cancel_id);
                OrderBody::SpotCancel {
                    account_id: self.account_id,
                    cancels: vec![SpotCancelItem {
                        symbol_id: symbol.id,
                        cancel_id: cancel_id.to_owned(),
                        order_id,
                        original: original.map(str::to_owned),
                    }],
                }
                .prepare(network, preview, reference)
            }
            Market::Perps => OrderBody::PerpsCancel {
                account_id: self.account_id,
                cancels: vec![PerpsCancelItem {
                    symbol_id: symbol.id,
                    target: self.target.clone(),
                }],
            }
            .prepare(network, preview, reference),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub(in crate::trading::actions) struct SpotCancelItem {
    #[serde(rename = "symbolID")]
    symbol_id: u64,
    #[serde(rename = "clOrdID")]
    pub(in crate::trading::actions) cancel_id: String,
    #[serde(rename = "orderID", skip_serializing_if = "Option::is_none")]
    pub(in crate::trading::actions) order_id: Option<u64>,
    #[serde(rename = "origClOrdID", skip_serializing_if = "Option::is_none")]
    pub(in crate::trading::actions) original: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(in crate::trading::actions) struct PerpsCancelItem {
    #[serde(rename = "symbolID")]
    symbol_id: u64,
    #[serde(flatten)]
    pub(in crate::trading::actions) target: OrderReference,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScheduleCancel {
    #[serde(rename = "accountID")]
    pub account_id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheduled_timestamp: Option<u64>,
}

pub(in crate::trading::actions) fn schedule_cancel(
    body: &ScheduleCancel,
    network: Network,
    market: Market,
) -> Result<PreparedAction> {
    if body.scheduled_timestamp == Some(0) {
        return Err(invalid("scheduledTimestamp must be positive or omitted"));
    }
    prepare(
        network,
        market,
        ActionKind::ScheduleCancel,
        body.account_id,
        body,
    )
}
