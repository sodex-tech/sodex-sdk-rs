//! Spot, perpetual futures, and public Trading API operations.

mod actions;
pub use actions::orders::batch::MAX_BATCH_SIZE;
pub mod models;
pub mod read_types;
pub mod signing;

#[cfg(feature = "http")]
mod client;
#[cfg(feature = "http")]
mod instrument;
#[cfg(feature = "ws")]
pub mod ws;
#[cfg(feature = "ws")]
pub mod ws_types;

#[cfg(feature = "http")]
pub use client::trader;
#[cfg(feature = "http")]
pub use client::{
    AccountQuery, BatchItem, HistoryQuery, MarketQuery, Submission, TradingClient, UserQuery,
};

/// Advanced order, strategy, and account actions.
pub mod advanced {
    pub use super::actions::{
        AdvancedAction, Collateral, Credit, Dca, DcaChanges, DcaModification, DcaSchedule,
        Leverage, Margin, ModifyOrders, ModifyStop, ReplaceOrders, Replacement, ScheduleCancel,
        ScheduleKind, StopChanges, StopModification, StrategyCancel, Twap, TwapTrigger,
        prepare_batch,
    };
}

pub mod authorization {
    pub use super::actions::authorization::{
        Authorization, BuilderApproval, KeyPolicy, RegisterKey,
    };
}

pub mod transfer {
    pub use super::actions::transfer::{Transfer, TransferCoin, TransferRoute};
}

pub mod account_types {
    pub use super::models::snapshot::{
        Builder, CreditAccountInfo, CreditMarginTable, DcaOrder, PerpsAccountState, PerpsBalance,
        PerpsBalanceDetailed, PerpsOrder, PerpsPosition, PerpsSymbolConfig, SpotAccountState,
        SpotBalance, SpotOrder, TwapOrder,
    };
}

pub mod types {
    pub use super::models::rest::market::{
        MarginTier, OrderBook, OrderRules, PerpsSymbol, SpotSymbol, Symbol, SymbolRules,
    };
}
