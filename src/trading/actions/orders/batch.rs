use super::{
    cancel::{PerpsCancelItem, SpotCancelItem},
    place::{OrderBuilder, PerpsOrderItem, SpotOrderItem},
    validation::invalid,
};

use crate::trading::actions::{kind::ActionKind, prepared::PreparedAction};
use crate::{Market, Network, Result};

use serde::Serialize;
use serde_json::{Value, json};

#[cfg(test)]
mod tests;

// Matches the gateway and Nova transaction limit so oversized batches fail before signing.
pub const MAX_BATCH_SIZE: usize = 100;

pub(in crate::trading) fn check_batch_size(count: usize) -> Result<()> {
    if (1..=MAX_BATCH_SIZE).contains(&count) {
        Ok(())
    } else {
        Err(invalid(format!(
            "batch must contain 1–{MAX_BATCH_SIZE} items"
        )))
    }
}

pub(in crate::trading) fn unique(ids: &[String]) -> Result<()> {
    if ids.iter().collect::<std::collections::HashSet<_>>().len() == ids.len() {
        Ok(())
    } else {
        Err(invalid("batch contains duplicate references"))
    }
}

// The field order here is also the Gateway's EIP-712 payload serialization order.
#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub(in crate::trading::actions) enum OrderBody {
    SpotOrder {
        #[serde(rename = "accountID")]
        account_id: u64,
        orders: Vec<SpotOrderItem>,
        #[serde(skip_serializing_if = "Option::is_none")]
        builder: Option<OrderBuilder>,
    },
    PerpsOrder {
        #[serde(rename = "accountID")]
        account_id: u64,
        #[serde(rename = "symbolID")]
        symbol_id: u64,
        orders: Vec<PerpsOrderItem>,
        #[serde(skip_serializing_if = "Option::is_none")]
        builder: Option<OrderBuilder>,
    },
    SpotCancel {
        #[serde(rename = "accountID")]
        account_id: u64,
        cancels: Vec<SpotCancelItem>,
    },
    PerpsCancel {
        #[serde(rename = "accountID")]
        account_id: u64,
        cancels: Vec<PerpsCancelItem>,
    },
}

impl OrderBody {
    fn account_id(&self) -> u64 {
        match self {
            Self::SpotOrder { account_id, .. }
            | Self::PerpsOrder { account_id, .. }
            | Self::SpotCancel { account_id, .. }
            | Self::PerpsCancel { account_id, .. } => *account_id,
        }
    }

    pub(super) fn prepare(
        self,
        network: Network,
        mut preview: Value,
        reference: String,
    ) -> Result<PreparedAction> {
        if let Self::SpotOrder {
            builder: Some(builder),
            ..
        }
        | Self::PerpsOrder {
            builder: Some(builder),
            ..
        } = &self
        {
            crate::trading::authorization::BuilderApproval {
                id: builder.id,
                fee: builder.fee,
            }
            .validate()?;
            preview["builder"] = json!(builder);
        }
        let (market, name) = match self {
            Self::SpotOrder { .. } => (Market::Spot, ActionKind::BatchNewOrder),
            Self::PerpsOrder { .. } => (Market::Perps, ActionKind::NewOrder),
            Self::SpotCancel { .. } => (Market::Spot, ActionKind::BatchCancelOrder),
            Self::PerpsCancel { .. } => (Market::Perps, ActionKind::CancelOrder),
        };
        PreparedAction::new(network, market, name, &self, preview, reference)
            .map(|action| action.with_order_body(self))
    }

    pub(in crate::trading::actions) fn spot_single(&self) -> Result<(ActionKind, String)> {
        #[derive(Serialize)]
        struct Single<T> {
            #[serde(rename = "accountID")]
            account_id: u64,
            #[serde(flatten)]
            item: T,
            #[serde(skip_serializing_if = "Option::is_none")]
            builder: Option<OrderBuilder>,
        }

        let (kind, body) = match self {
            Self::SpotOrder {
                account_id,
                orders,
                builder,
            } if orders.len() == 1 => (
                ActionKind::NewOrder,
                serde_json::to_string(&Single {
                    account_id: *account_id,
                    item: &orders[0],
                    builder: *builder,
                }),
            ),
            Self::SpotCancel {
                account_id,
                cancels,
            } if cancels.len() == 1 => (
                ActionKind::CancelOrder,
                serde_json::to_string(&Single {
                    account_id: *account_id,
                    item: &cancels[0],
                    builder: None,
                }),
            ),
            _ => {
                return Err(invalid(
                    "direct submission requires one Spot order or cancellation",
                ));
            }
        };
        Ok((kind, body.map_err(|error| invalid(error.to_string()))?))
    }

    fn append(&mut self, other: &Self) -> Result<()> {
        if self.account_id() != other.account_id() {
            return Err(invalid("batch items must share an account"));
        }
        match (self, other) {
            (
                Self::SpotOrder {
                    orders, builder, ..
                },
                Self::SpotOrder {
                    orders: next,
                    builder: next_builder,
                    ..
                },
            ) => {
                if builder != next_builder {
                    return Err(invalid(
                        "Spot batch placements must share builder attribution",
                    ));
                }
                orders.extend_from_slice(next)
            }
            (
                Self::PerpsOrder {
                    orders,
                    symbol_id,
                    builder,
                    ..
                },
                Self::PerpsOrder {
                    orders: next,
                    symbol_id: next_symbol,
                    builder: next_builder,
                    ..
                },
            ) if symbol_id == next_symbol => {
                if builder != next_builder {
                    return Err(invalid(
                        "Perps batch placements must share builder attribution",
                    ));
                }
                orders.extend_from_slice(next)
            }
            (Self::SpotCancel { cancels, .. }, Self::SpotCancel { cancels: next, .. }) => {
                cancels.extend_from_slice(next)
            }
            (Self::PerpsCancel { cancels, .. }, Self::PerpsCancel { cancels: next, .. }) => {
                cancels.extend_from_slice(next)
            }
            _ => {
                return Err(invalid(
                    "batch items must share action, market and Perps placement symbol",
                ));
            }
        }
        Ok(())
    }
}

/// Combine validated placements or cancellations, preserving input order. Perps
/// placements share one symbol. Placements share builder attribution. All items share one action, market, network and account.
pub fn prepare_batch(items: &[PreparedAction]) -> Result<PreparedAction> {
    check_batch_size(items.len())?;
    let first = &items[0];
    let mut body = first.single_order_body()?.clone();
    for item in &items[1..] {
        if first.network() != item.network() {
            return Err(invalid("batch items must share a network"));
        }
        body.append(item.single_order_body()?)?;
    }
    let references: Vec<_> = items
        .iter()
        .map(|item| item.spot_cancel_id().unwrap_or(item.reference()).to_owned())
        .collect();
    unique(&references)?;
    let previews: Vec<_> = items.iter().map(PreparedAction::preview).collect();
    let preview = json!({"account_id":body.account_id(),"items":previews});
    body.prepare(first.network(), preview, references.join(","))
        .map(|action| action.with_batch(references))
}
