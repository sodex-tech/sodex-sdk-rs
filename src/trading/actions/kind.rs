use super::orders::cancel::OrderReference;

/// Identifies an exchange action in both signing and HTTP submission.
#[derive(Debug, Clone)]
pub(in crate::trading) enum ActionKind {
    NewOrder,
    CancelOrder,
    BatchNewOrder,
    BatchCancelOrder,
    RevokeApiKey,
    TransferAsset,
    ReplaceOrder,
    ModifyOrder(OrderReference),
    ModifyStops(Vec<OrderReference>),
    ModifyDcas(Vec<OrderReference>),
    ScheduleCancel,
    UpdateLeverage,
    UpdateCollateral,
    UpdateMargin,
    UpdateCredit,
    NewTwapOrder,
    CancelTwapOrder(u64),
    NewDcaOrder,
    CancelDcaOrder(u64),
}

impl ActionKind {
    pub(in crate::trading) fn name(&self) -> &'static str {
        match self {
            Self::NewOrder => "newOrder",
            Self::CancelOrder => "cancelOrder",
            Self::BatchNewOrder => "batchNewOrder",
            Self::BatchCancelOrder => "batchCancelOrder",
            Self::RevokeApiKey => "revokeAPIKey",
            Self::TransferAsset => "transferAsset",
            Self::ReplaceOrder => "replaceOrder",
            Self::ModifyOrder(_) => "modifyOrder",
            Self::ModifyStops(_) | Self::ModifyDcas(_) => "modifyOrders",
            Self::ScheduleCancel => "scheduleCancel",
            Self::UpdateLeverage => "updateLeverage",
            Self::UpdateCollateral => "updateCollateral",
            Self::UpdateMargin => "updateMargin",
            Self::UpdateCredit => "updateCredit",
            Self::NewTwapOrder => "newTwapOrder",
            Self::CancelTwapOrder(_) => "cancelTwapOrder",
            Self::NewDcaOrder => "newDcaOrder",
            Self::CancelDcaOrder(_) => "cancelDcaOrder",
        }
    }

    #[cfg(feature = "http")]
    pub(in crate::trading) fn route(&self) -> (reqwest::Method, &'static [&'static str]) {
        use reqwest::Method;
        match self {
            Self::NewOrder => (Method::POST, &["trade", "orders"]),
            Self::CancelOrder => (Method::DELETE, &["trade", "orders"]),
            Self::BatchNewOrder => (Method::POST, &["trade", "orders", "batch"]),
            Self::BatchCancelOrder => (Method::DELETE, &["trade", "orders", "batch"]),
            Self::RevokeApiKey => (Method::DELETE, &["accounts", "api-keys"]),
            Self::TransferAsset => (Method::POST, &["accounts", "transfers"]),
            Self::ReplaceOrder => (Method::POST, &["trade", "orders", "replace"]),
            Self::ModifyOrder(_) => (Method::POST, &["trade", "orders", "modify"]),
            Self::ModifyStops(_) => (Method::POST, &["trade", "stops", "modify"]),
            Self::ModifyDcas(_) => (Method::POST, &["trade", "dcas", "modify"]),
            Self::ScheduleCancel => (Method::POST, &["trade", "orders", "schedule-cancel"]),
            Self::UpdateLeverage => (Method::POST, &["trade", "leverage"]),
            Self::UpdateCollateral => (Method::POST, &["trade", "collateral"]),
            Self::UpdateMargin => (Method::POST, &["trade", "margin"]),
            Self::UpdateCredit => (Method::POST, &["trade", "credit"]),
            Self::NewTwapOrder => (Method::POST, &["trade", "twaps"]),
            Self::CancelTwapOrder(_) => (Method::DELETE, &["trade", "twaps"]),
            Self::NewDcaOrder => (Method::POST, &["trade", "dcas"]),
            Self::CancelDcaOrder(_) => (Method::DELETE, &["trade", "dcas"]),
        }
    }
}
