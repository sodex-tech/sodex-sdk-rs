use crate::Decimal;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TradingHours {
    pub market: String,
    pub timezone: String,
    pub reference_timestamp: i64,
    pub week_start_date: String,
    pub week_end_date: String,
    pub current_session: String,
    pub holiday_calendar_year: i32,
    pub trading_hours: Vec<TradingDay>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TradingDay {
    pub trading_date: String,
    pub is_holiday: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub holiday_name: String,
    pub sessions: Vec<TradingSession>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TradingSession {
    pub session: String,
    pub start_timestamp: i64,
    pub end_timestamp: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NextTradingDay {
    pub coin: String,
    pub market: String,
    pub trading_date: String,
    /// Vault cutoff at 08:30 Asia/Shanghai on the trading date, in Unix milliseconds.
    pub trading_start_timestamp: i64,
}

/// Compatibility model shared by both markets. Use SpotSymbol or PerpsSymbol for schema validation.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Symbol {
    pub id: u64,
    pub name: String,
    pub display_name: String,
    #[serde(default)]
    pub base_coin: String,
    #[serde(default)]
    pub quote_coin: String,
    pub tick_size: Decimal,
    pub step_size: Decimal,
    pub min_price: Decimal,
    pub max_price: Decimal,
    pub min_quantity: Decimal,
    pub max_quantity: Decimal,
    pub market_min_quantity: Decimal,
    pub market_max_quantity: Decimal,
    pub min_notional: Decimal,
    pub max_notional: Decimal,
    pub status: String,
    #[serde(rename = "baseCoinID", skip_serializing_if = "Option::is_none")]
    pub base_coin_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_coin_precision: Option<u8>,
    #[serde(rename = "quoteCoinID", skip_serializing_if = "Option::is_none")]
    pub quote_coin_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote_coin_precision: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_precision: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quantity_precision: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub buy_limit_up_ratio: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sell_limit_down_ratio: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub market_deviation_ratio: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maker_fee: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taker_fee: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fee_discount: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_interest_cap: Option<Decimal>,
    #[serde(rename = "openInterestCapUSD", skip_serializing_if = "Option::is_none")]
    pub open_interest_cap_usd: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_leverage: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub init_leverage: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin_tiers: Option<Vec<MarginTier>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub funding_interval: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interest_rate: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_funding_rate: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_funding_rate: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub funding_discount: Option<Decimal>,
    /// Additional gateway fields are retained for forward compatibility.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Borrowed validation inputs for an order. Obtained from a market query without
/// copying market metadata or re-encoding a gateway response.
#[derive(Clone, Copy)]
pub struct OrderRules<'a> {
    pub(crate) market: Option<crate::Market>,
    pub(crate) id: u64,
    pub(crate) name: &'a str,
    pub(crate) status: &'a str,
    pub(crate) base_coin: &'a str,
    pub(crate) quote_coin: &'a str,
    pub(crate) quote_coin_precision: Option<u8>,
    pub(crate) price_precision: Option<i32>,
    pub(crate) quantity_precision: Option<i32>,
    pub(crate) tick_size: Decimal,
    pub(crate) step_size: Decimal,
    pub(crate) min_price: Decimal,
    pub(crate) max_price: Decimal,
    pub(crate) min_quantity: Decimal,
    pub(crate) max_quantity: Decimal,
    pub(crate) market_min_quantity: Decimal,
    pub(crate) market_max_quantity: Decimal,
    pub(crate) min_notional: Decimal,
    pub(crate) max_notional: Decimal,
}

impl<'a> From<&'a Symbol> for OrderRules<'a> {
    fn from(symbol: &'a Symbol) -> Self {
        Self {
            market: None,
            id: symbol.id,
            name: &symbol.name,
            status: &symbol.status,
            base_coin: &symbol.base_coin,
            quote_coin: &symbol.quote_coin,
            quote_coin_precision: symbol.quote_coin_precision,
            price_precision: symbol.price_precision,
            quantity_precision: symbol.quantity_precision,
            tick_size: symbol.tick_size,
            step_size: symbol.step_size,
            min_price: symbol.min_price,
            max_price: symbol.max_price,
            min_quantity: symbol.min_quantity,
            max_quantity: symbol.max_quantity,
            market_min_quantity: symbol.market_min_quantity,
            market_max_quantity: symbol.market_max_quantity,
            min_notional: symbol.min_notional,
            max_notional: symbol.max_notional,
        }
    }
}

impl<'a> OrderRules<'a> {
    fn typed(
        market: crate::Market,
        rules: &'a SymbolRules,
        base_coin: &'a str,
        quote_coin: &'a str,
        quote_coin_precision: Option<u8>,
    ) -> Self {
        Self {
            market: Some(market),
            id: rules.id,
            name: &rules.name,
            status: &rules.status,
            base_coin,
            quote_coin,
            quote_coin_precision,
            price_precision: Some(rules.price_precision),
            quantity_precision: Some(rules.quantity_precision),
            tick_size: rules.tick_size,
            step_size: rules.step_size,
            min_price: rules.min_price,
            max_price: rules.max_price,
            min_quantity: rules.min_quantity,
            max_quantity: rules.max_quantity,
            market_min_quantity: rules.market_min_quantity,
            market_max_quantity: rules.market_max_quantity,
            min_notional: rules.min_notional,
            max_notional: rules.max_notional,
        }
    }

    pub(crate) fn check_market(&self, market: crate::Market) -> crate::Result<()> {
        if self.market.is_some_and(|expected| expected != market) {
            return Err(crate::Error::new(
                crate::ErrorKind::InvalidInput,
                "symbol belongs to a different market",
            ));
        }
        Ok(())
    }
}

impl<'a> From<&'a SpotSymbol> for OrderRules<'a> {
    fn from(symbol: &'a SpotSymbol) -> Self {
        Self::typed(
            crate::Market::Spot,
            &symbol.rules,
            symbol.base_coin.as_deref().unwrap_or_default(),
            symbol.quote_coin.as_deref().unwrap_or_default(),
            symbol.quote_coin_precision,
        )
    }
}

impl<'a> From<&'a PerpsSymbol> for OrderRules<'a> {
    fn from(symbol: &'a PerpsSymbol) -> Self {
        Self::typed(
            crate::Market::Perps,
            &symbol.rules,
            &symbol.base_coin,
            &symbol.quote_coin,
            Some(symbol.quote_coin_precision),
        )
    }
}

/// Trading rules required for both Spot and Perps market records.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SymbolRules {
    pub id: u64,
    pub name: String,
    pub display_name: String,
    #[serde(rename = "quoteCoinID")]
    pub quote_coin_id: u64,
    pub price_precision: i32,
    pub quantity_precision: i32,
    pub tick_size: Decimal,
    pub step_size: Decimal,
    pub min_price: Decimal,
    pub max_price: Decimal,
    pub min_quantity: Decimal,
    pub max_quantity: Decimal,
    pub market_min_quantity: Decimal,
    pub market_max_quantity: Decimal,
    pub min_notional: Decimal,
    pub max_notional: Decimal,
    pub buy_limit_up_ratio: Decimal,
    pub sell_limit_down_ratio: Decimal,
    pub market_deviation_ratio: Decimal,
    pub maker_fee: Decimal,
    pub taker_fee: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fee_discount: Option<Decimal>,
    pub status: String,
}

/// Spot market metadata with Spot-specific required fields.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotSymbol {
    #[serde(flatten)]
    pub rules: SymbolRules,
    #[serde(rename = "baseCoinID")]
    pub base_coin_id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_coin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_coin_precision: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote_coin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote_coin_precision: Option<u8>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Perpetual market metadata with required risk and funding parameters.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerpsSymbol {
    #[serde(flatten)]
    pub rules: SymbolRules,
    pub base_coin: String,
    pub quote_coin: String,
    pub quote_coin_precision: u8,
    pub max_leverage: u32,
    pub init_leverage: u32,
    pub margin_tiers: Vec<MarginTier>,
    pub funding_interval: u32,
    pub interest_rate: Decimal,
    pub max_funding_rate: Decimal,
    pub min_funding_rate: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub funding_discount: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_interest_cap: Option<Decimal>,
    #[serde(rename = "openInterestCapUSD", skip_serializing_if = "Option::is_none")]
    pub open_interest_cap_usd: Option<Decimal>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A perpetual market's leverage and maintenance margin tier.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarginTier {
    pub max_notional_value: Decimal,
    pub maintenance_margin_rate: Decimal,
    pub max_leverage: u32,
    pub maintenance_deduction: Decimal,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderBook {
    /// Gateway block timestamp in milliseconds since the Unix epoch.
    pub block_time: u64,
    pub block_height: u64,
    #[serde(rename = "updateID")]
    pub update_id: u64,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub bids: Vec<(Decimal, Decimal)>,
    #[serde(default, deserialize_with = "crate::serde_helpers::vec_or_null")]
    pub asks: Vec<(Decimal, Decimal)>,
}

impl OrderBook {
    pub fn best_bid(&self) -> Option<(Decimal, Decimal)> {
        self.bids.iter().copied().max_by_key(|level| level.0)
    }

    pub fn best_ask(&self) -> Option<(Decimal, Decimal)> {
        self.asks.iter().copied().min_by_key(|level| level.0)
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candle {
    #[serde(rename = "t")]
    pub start_timestamp: u64,
    #[serde(rename = "o")]
    pub open_price: Decimal,
    #[serde(rename = "h")]
    pub high_price: Decimal,
    #[serde(rename = "l")]
    pub low_price: Decimal,
    #[serde(rename = "c")]
    pub close_price: Decimal,
    #[serde(rename = "v")]
    pub base_volume: Decimal,
    #[serde(rename = "q")]
    pub quote_volume: Decimal,
    #[serde(rename = "n", skip_serializing_if = "Option::is_none")]
    pub trades: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Trade {
    #[serde(rename = "t")]
    pub trade_id: u64,
    #[serde(rename = "T")]
    pub trade_time: u64,
    #[serde(rename = "s")]
    pub symbol: String,
    #[serde(rename = "S")]
    pub side: String,
    #[serde(rename = "p")]
    pub price: Decimal,
    #[serde(rename = "q")]
    pub quantity: Decimal,
    #[serde(rename = "bi", skip_serializing_if = "Option::is_none")]
    pub buyer: Option<u64>,
    #[serde(rename = "si", skip_serializing_if = "Option::is_none")]
    pub seller: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotTicker {
    pub symbol: String,
    #[serde(rename = "lastPx")]
    pub last_price: Decimal,
    #[serde(rename = "lastSz", skip_serializing_if = "Option::is_none")]
    pub last_size: Option<Decimal>,
    #[serde(rename = "openPx")]
    pub open_price: Decimal,
    #[serde(rename = "highPx")]
    pub high_price: Decimal,
    #[serde(rename = "lowPx")]
    pub low_price: Decimal,
    #[serde(rename = "volume")]
    pub base_volume: Decimal,
    pub quote_volume: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vwap: Option<Decimal>,
    pub change: Decimal,
    pub change_pct: serde_json::Number,
    #[serde(rename = "askPx")]
    pub ask_price: Decimal,
    #[serde(rename = "askSz")]
    pub ask_size: Decimal,
    #[serde(rename = "bidPx")]
    pub bid_price: Decimal,
    #[serde(rename = "bidSz")]
    pub bid_size: Decimal,
    pub open_time: u64,
    pub close_time: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerpsTicker {
    pub symbol: String,
    #[serde(rename = "lastPx")]
    pub last_price: Decimal,
    #[serde(rename = "lastSz", skip_serializing_if = "Option::is_none")]
    pub last_size: Option<Decimal>,
    #[serde(rename = "openPx")]
    pub open_price: Decimal,
    #[serde(rename = "highPx")]
    pub high_price: Decimal,
    #[serde(rename = "lowPx")]
    pub low_price: Decimal,
    #[serde(rename = "volume")]
    pub base_volume: Decimal,
    pub quote_volume: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vwap: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change_pct: Option<serde_json::Number>,
    #[serde(rename = "askPx")]
    pub ask_price: Decimal,
    #[serde(rename = "askSz")]
    pub ask_size: Decimal,
    #[serde(rename = "bidPx")]
    pub bid_price: Decimal,
    #[serde(rename = "bidSz")]
    pub bid_size: Decimal,
    pub open_time: u64,
    pub close_time: u64,
    pub funding_rate: Decimal,
    pub next_funding_time: u64,
    pub index_price: Decimal,
    pub mark_price: Decimal,
    pub open_interest: Decimal,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MiniTicker {
    pub symbol: String,
    #[serde(rename = "lastPx")]
    pub last_price: Decimal,
    #[serde(rename = "openPx")]
    pub open_price: Decimal,
    #[serde(rename = "highPx")]
    pub high_price: Decimal,
    #[serde(rename = "lowPx")]
    pub low_price: Decimal,
    #[serde(rename = "volume")]
    pub base_volume: Decimal,
    pub quote_volume: Decimal,
    pub open_time: u64,
    pub close_time: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BookTicker {
    pub symbol: String,
    #[serde(rename = "askPx")]
    pub ask_price: Decimal,
    #[serde(rename = "askSz")]
    pub ask_size: Decimal,
    #[serde(rename = "bidPx")]
    pub bid_price: Decimal,
    #[serde(rename = "bidSz")]
    pub bid_size: Decimal,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkPriceTicker {
    pub symbol: String,
    pub open_interest: Decimal,
    pub mark_price: Decimal,
    pub index_price: Decimal,
    pub funding_rate: Decimal,
    pub next_funding_time: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotCoin {
    pub id: u64,
    pub name: String,
    pub precision: u32,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerpsCoin {
    pub id: u64,
    pub name: String,
    pub precision: u32,
    pub margin_ratio: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<Decimal>,
}
