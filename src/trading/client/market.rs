use super::{HistoryQuery, TradingClient, perps_only};

use crate::trading::models::rest::market::{
    self as model, OrderBook, PerpsSymbol, SpotSymbol, Symbol,
};
use crate::{Error, ErrorKind, Market, Result, transport};

use serde_json::Value;

#[derive(Debug, Clone, Copy)]
pub enum MarketQuery {
    Coins,
    Tickers,
    MiniTickers,
    BookTickers,
    MarkPrices,
}

impl TradingClient {
    /// Read the trading sessions for the week containing `timestamp` (Unix milliseconds).
    /// Market codes are case-sensitive: `US`, `CN`, `HK`, `JP`, `KR`, `CME_EQUITY`,
    /// `CME_BASE_METALS`, and `CME_ENERGY`.
    pub async fn trading_hours(&self, market: &str, timestamp: u64) -> Result<model::TradingHours> {
        transport::decode_data(
            self.get(
                self.config.gateway(),
                &["api", "v1", "public", "trading-hours"],
                &[("market", market), ("timestamp", &timestamp.to_string())],
            )
            .await?,
        )
    }

    /// Read the first eligible trading day whose vault deadline (08:30 Asia/Shanghai)
    /// is strictly after `timestamp` (Unix milliseconds).
    pub async fn next_trading_day(
        &self,
        coin: &str,
        timestamp: u64,
    ) -> Result<model::NextTradingDay> {
        transport::decode_data(
            self.get(
                self.config.gateway(),
                &["api", "v1", "public", "next-trading-day"],
                &[
                    ("type", "vault"),
                    ("coin", coin),
                    ("timestamp", &timestamp.to_string()),
                ],
            )
            .await?,
        )
    }

    /// Read the gateway clock in milliseconds since the Unix epoch.
    pub async fn server_time(&self) -> Result<u64> {
        let response = self
            .get_envelope(self.config.gateway(), &["api", "v1", "time"], &())
            .await?;
        response.timestamp.ok_or_else(|| {
            Error::new(
                ErrorKind::DecodeFailed,
                "trading response is missing timestamp",
            )
        })
    }

    /// Read the global trading status as reported by the gateway.
    pub async fn trading_status(&self) -> Result<String> {
        transport::decode_data(
            self.get(self.config.gateway(), &["api", "v1", "status"], &())
                .await?,
        )
    }

    /// Read shared symbol metadata. See [`Self::spot_symbols`] and [`Self::perps_symbols`]
    /// for market-specific types, or [`Self::symbols_json`] for the wire payload.
    pub async fn symbols(&self, market: Market) -> Result<Vec<Symbol>> {
        transport::decode_data(self.symbols_json(market, None).await?)
    }

    /// Read Spot metadata, optionally filtered by symbol name.
    pub async fn spot_symbols(&self, symbol: Option<&str>) -> Result<Vec<SpotSymbol>> {
        transport::decode_data(self.symbols_json(Market::Spot, symbol).await?)
    }

    /// Read perpetual metadata, optionally filtered by symbol name.
    pub async fn perps_symbols(&self, symbol: Option<&str>) -> Result<Vec<PerpsSymbol>> {
        transport::decode_data(self.symbols_json(Market::Perps, symbol).await?)
    }

    /// Read the complete market metadata payload, including unmodeled fields and wire values.
    /// See [`Self::symbols`] for the shared typed metadata.
    pub async fn symbols_json(&self, market: Market, symbol: Option<&str>) -> Result<Value> {
        let query: Vec<_> = symbol
            .map(|symbol| ("symbol", symbol))
            .into_iter()
            .collect();
        self.get_market(market, &["markets", "symbols"], &query)
            .await
    }

    pub async fn order_book(
        &self,
        market: Market,
        symbol: &str,
        limit: Option<u32>,
    ) -> Result<OrderBook> {
        if limit.is_some_and(|limit| !(1..=1000).contains(&limit)) {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "book depth must be between 1 and 1000",
            ));
        }
        transport::decode_data(
            self.get_market(
                market,
                &["markets", symbol, "orderbook"],
                &limit_query(limit),
            )
            .await?,
        )
    }

    /// Compatibility raw query. For typed results see [Self::market_candles].
    pub async fn candles(
        &self,
        market: Market,
        symbol: &str,
        interval: &str,
        history: &HistoryQuery<'_>,
    ) -> Result<Value> {
        self.candles_json(market, symbol, interval, history).await
    }

    /// Read the gateway JSON payload, including unmodeled fields.
    pub async fn candles_json(
        &self,
        market: Market,
        symbol: &str,
        interval: &str,
        history: &HistoryQuery<'_>,
    ) -> Result<Value> {
        #[derive(serde::Serialize)]
        struct KlinesQuery<'a> {
            #[serde(flatten)]
            history: HistoryQuery<'a>,
            interval: &'a str,
        }
        let query = KlinesQuery {
            history: history.time_range(),
            interval,
        };
        self.get_market(market, &["markets", symbol, "klines"], &query)
            .await
    }

    /// Compatibility raw query. For typed results see [Self::market_trades].
    pub async fn recent_trades(
        &self,
        market: Market,
        symbol: &str,
        limit: Option<u32>,
    ) -> Result<Value> {
        self.recent_trades_json(market, symbol, limit).await
    }

    /// Read the gateway JSON payload, including unmodeled fields.
    pub async fn recent_trades_json(
        &self,
        market: Market,
        symbol: &str,
        limit: Option<u32>,
    ) -> Result<Value> {
        self.get_market(market, &["markets", symbol, "trades"], &limit_query(limit))
            .await
    }

    /// Compatibility raw query. For typed results see [Self::perps_tickers].
    pub async fn market_data(
        &self,
        market: Market,
        kind: MarketQuery,
        filter: Option<&str>,
    ) -> Result<Value> {
        self.market_data_json(market, kind, filter).await
    }

    /// Read the gateway JSON payload, including unmodeled fields.
    pub async fn market_data_json(
        &self,
        market: Market,
        kind: MarketQuery,
        filter: Option<&str>,
    ) -> Result<Value> {
        let (route, parameter) = match kind {
            MarketQuery::Coins => ("coins", "coin"),
            MarketQuery::Tickers => ("tickers", "symbol"),
            MarketQuery::MiniTickers => ("miniTickers", "symbol"),
            MarketQuery::BookTickers => ("bookTickers", "symbol"),
            MarketQuery::MarkPrices if market == Market::Perps => ("mark-prices", "symbol"),
            MarketQuery::MarkPrices => return Err(perps_only()),
        };
        let query: Vec<_> = filter.map(|value| (parameter, value)).into_iter().collect();
        self.get_market(market, &["markets", route], &query).await
    }

    /// Read typed OHLCV candles. Use [Self::candles_json] for raw gateway data.
    pub async fn market_candles(
        &self,
        market: Market,
        symbol: &str,
        interval: &str,
        history: &HistoryQuery<'_>,
    ) -> Result<Vec<model::Candle>> {
        transport::decode_data(self.candles_json(market, symbol, interval, history).await?)
    }

    /// Read typed public trades. Use [Self::recent_trades_json] for raw gateway data.
    pub async fn market_trades(
        &self,
        market: Market,
        symbol: &str,
        limit: Option<u32>,
    ) -> Result<Vec<model::Trade>> {
        transport::decode_data(self.recent_trades_json(market, symbol, limit).await?)
    }

    pub async fn spot_coins(&self, filter: Option<&str>) -> Result<Vec<model::SpotCoin>> {
        transport::decode_data(
            self.market_data_json(Market::Spot, MarketQuery::Coins, filter)
                .await?,
        )
    }

    pub async fn perps_coins(&self, filter: Option<&str>) -> Result<Vec<model::PerpsCoin>> {
        transport::decode_data(
            self.market_data_json(Market::Perps, MarketQuery::Coins, filter)
                .await?,
        )
    }

    pub async fn spot_tickers(&self, filter: Option<&str>) -> Result<Vec<model::SpotTicker>> {
        transport::decode_data(
            self.market_data_json(Market::Spot, MarketQuery::Tickers, filter)
                .await?,
        )
    }

    pub async fn perps_tickers(&self, filter: Option<&str>) -> Result<Vec<model::PerpsTicker>> {
        transport::decode_data(
            self.market_data_json(Market::Perps, MarketQuery::Tickers, filter)
                .await?,
        )
    }

    pub async fn mini_tickers(
        &self,
        market: Market,
        filter: Option<&str>,
    ) -> Result<Vec<model::MiniTicker>> {
        transport::decode_data(
            self.market_data_json(market, MarketQuery::MiniTickers, filter)
                .await?,
        )
    }

    pub async fn book_tickers(
        &self,
        market: Market,
        filter: Option<&str>,
    ) -> Result<Vec<model::BookTicker>> {
        transport::decode_data(
            self.market_data_json(market, MarketQuery::BookTickers, filter)
                .await?,
        )
    }

    pub async fn mark_prices(&self, filter: Option<&str>) -> Result<Vec<model::MarkPriceTicker>> {
        transport::decode_data(
            self.market_data_json(Market::Perps, MarketQuery::MarkPrices, filter)
                .await?,
        )
    }

    /// Query the symbol directly, then search the full catalog if the gateway reports a miss.
    pub async fn resolve_symbol(&self, market: Market, name: &str) -> Result<Symbol> {
        let targeted: Result<Vec<Symbol>> = self
            .symbols_json(market, Some(name))
            .await
            .and_then(transport::decode_data);
        let symbols = match targeted {
            Ok(symbols) if symbols.is_empty() => self.symbols(market).await?,
            Ok(symbols) => symbols,
            Err(err)
                if err.kind == ErrorKind::BusinessRejected
                    && err
                        .message
                        .to_ascii_lowercase()
                        .contains("symbol not found") =>
            {
                self.symbols(market).await?
            }
            Err(err) => return Err(err),
        };
        symbols
            .into_iter()
            .find(|symbol| symbol.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| {
                Error::new(
                    ErrorKind::InvalidInput,
                    format!("unknown {} symbol {name}", market.name()),
                )
            })
    }
}

fn limit_query(limit: Option<u32>) -> Vec<(&'static str, u32)> {
    limit.map(|limit| ("limit", limit)).into_iter().collect()
}

impl TradingClient {
    pub async fn transfer_coins(
        &self,
        market: Market,
    ) -> Result<Vec<crate::trading::transfer::TransferCoin>> {
        transport::decode_data(self.get_market(market, &["markets", "coins"], &()).await?)
    }
}
