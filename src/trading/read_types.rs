//! Compatibility exports for Trading protocol models.
pub use super::models::rest::account::{
    FeeRate, PerpsAccountBalances, PerpsAccountPositions, PerpsBalance, PerpsFunding,
    PerpsLiquidation, PerpsLiquidationBalance, PerpsLiquidationPosition, PerpsPosition,
    SpotAccountBalances, SpotBalance,
};
pub use super::models::rest::market::{
    BookTicker, Candle, MarkPriceTicker, MiniTicker, NextTradingDay, PerpsCoin, PerpsTicker,
    SpotCoin, SpotTicker, Trade, TradingDay, TradingHours, TradingSession,
};
pub use super::models::rest::orders::{
    AccountDcaOrder, AccountDcaOrders, AccountTrade, AccountTwapOrder, AccountTwapOrders, Builder,
    DcaSchedule, PerpsAccountOpenOrders, PerpsOrder, SpotAccountOpenOrders, SpotOrder,
};
pub use super::models::rest::user::{
    AccountApiKey, AccountApiKeys, AccountBuilder, AnnouncementArticle, AnnouncementDetail,
    AnnouncementList, BuilderFeeDailyStats, BuilderFeeStats, Builders, EVMAccountBalances,
    EVMBalance, Subaccount, UserSubaccounts, UserTransactionQuotaStats,
};
