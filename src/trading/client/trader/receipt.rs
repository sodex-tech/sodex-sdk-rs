use super::OrderRef;

use crate::trading::actions::kind::ActionKind;
use crate::{Error, trading::Submission};

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderStatus {
    Submitted,
    Rejected,
    Partial,
    Unknown,
}

#[derive(Debug)]
pub struct OrderOutcome {
    /// Request ID (or the original target for a Perps cancellation).
    pub reference: String,
    pub target: Option<OrderRef>,
    /// New client order ID for placements and replacements.
    pub client_order_id: Option<String>,
    pub order_id: Option<u64>,
    pub status: OrderStatus,
    pub error: Option<Error>,
}

#[derive(Debug)]
pub struct OrderReceipt {
    pub status: OrderStatus,
    /// One entry per submitted request, in input order.
    pub items: Vec<OrderOutcome>,
    pub submission: Submission,
}

fn status(value: &str) -> OrderStatus {
    match value {
        "submitted" | "accepted" => OrderStatus::Submitted,
        "rejected" => OrderStatus::Rejected,
        "partial" => OrderStatus::Partial,
        _ => OrderStatus::Unknown,
    }
}

fn order_id(value: &Value, status: OrderStatus) -> Option<u64> {
    if status != OrderStatus::Submitted {
        return None;
    }
    value["orderID"].as_u64().filter(|id| *id > 0)
}

impl OrderOutcome {
    /// Reference to the affected order after a successful submission.
    pub fn order_ref(&self) -> Option<OrderRef> {
        if self.status != OrderStatus::Submitted {
            return None;
        }
        self.client_order_id
            .as_ref()
            .map(OrderRef::client_id)
            .or_else(|| self.target.clone())
            .or_else(|| self.order_id.map(OrderRef::Id))
    }
}

impl OrderReceipt {
    pub(super) fn new(
        submission: Submission,
        request_ids: Vec<String>,
        targets: Vec<OrderRef>,
        kind: &ActionKind,
    ) -> Self {
        let overall = status(submission.status);
        let items = request_ids
            .into_iter()
            .enumerate()
            .map(|(index, reference)| {
                let client_order_id = matches!(
                    kind,
                    ActionKind::NewOrder | ActionKind::BatchNewOrder | ActionKind::ReplaceOrder
                )
                .then(|| reference.clone());
                let target = targets.get(index).cloned();
                if let Some(item) = submission.items.get(index) {
                    OrderOutcome {
                        reference,
                        target,
                        client_order_id,
                        order_id: item
                            .data
                            .as_ref()
                            .and_then(|data| order_id(data, status(item.status))),
                        status: status(item.status),
                        error: item.error.clone(),
                    }
                } else {
                    let data = submission.data.get(index).unwrap_or(&submission.data);
                    OrderOutcome {
                        reference,
                        target,
                        client_order_id,
                        order_id: match kind {
                            ActionKind::ModifyOrder(OrderRef::ClientId(id))
                                if data["clOrdID"].as_str() != Some(id) =>
                            {
                                None
                            }
                            _ => order_id(data, overall),
                        },
                        status: overall,
                        error: None,
                    }
                }
            })
            .collect();
        Self {
            status: overall,
            items,
            submission,
        }
    }
}
