use crate::{Address, Decimal, Error, ErrorKind, Result};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

// The Rust gateway caps each command at 1,000 names before state and quota lookups.
const MAX_TARGETS: usize = 1000;

// The gateway rejects WebSocket command frames above 32 KiB.
const MAX_COMMAND_BYTES: usize = 32 * 1024;

/// A Trading WebSocket subscription channel.
#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub enum Channel {
    Ticker,
    AllTicker,
    MiniTicker,
    AllMiniTicker,
    BookTicker,
    AllBookTicker,
    MarkPrice,
    AllMarkPrice,
    CoinPrice,
    AllCoinPrice,
    L2Book,
    L4Book,
    Candle,
    Trade,
    AccountState,
    AccountUpdate,
    AccountOrderUpdate,
    AccountTrade,
    AccountEvent,
}

impl Channel {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Ticker => "ticker",
            Self::AllTicker => "allTicker",
            Self::MiniTicker => "miniTicker",
            Self::AllMiniTicker => "allMiniTicker",
            Self::BookTicker => "bookTicker",
            Self::AllBookTicker => "allBookTicker",
            Self::MarkPrice => "markPrice",
            Self::AllMarkPrice => "allMarkPrice",
            Self::CoinPrice => "coinPrice",
            Self::AllCoinPrice => "allCoinPrice",
            Self::L2Book => "l2Book",
            Self::L4Book => "l4Book",
            Self::Candle => "candle",
            Self::Trade => "trade",
            Self::AccountState => "accountState",
            Self::AccountUpdate => "accountUpdate",
            Self::AccountOrderUpdate => "accountOrderUpdate",
            Self::AccountTrade => "accountTrade",
            Self::AccountEvent => "accountEvent",
        }
    }

    pub(super) fn list_fields(self) -> Option<(&'static str, &'static str)> {
        use Channel::*;
        match self {
            Ticker | MiniTicker | BookTicker | MarkPrice | Trade | AccountOrderUpdate
            | AccountTrade => Some(("symbols", "symbol")),
            CoinPrice => Some(("coins", "coin")),
            _ => None,
        }
    }

    pub(super) fn has_single_symbol(self) -> bool {
        matches!(self, Self::L2Book | Self::L4Book | Self::Candle)
    }

    pub(super) fn is_account(self) -> bool {
        use Channel::*;
        matches!(
            self,
            AccountState | AccountUpdate | AccountOrderUpdate | AccountTrade | AccountEvent
        )
    }

    pub(super) fn push_intervals(self) -> &'static [u64] {
        use Channel::*;
        match self {
            L2Book | AccountState => &[500, 1000, 3000],
            Candle => &[2000, 5000],
            Ticker | AllTicker | MiniTicker | AllMiniTicker | MarkPrice | AllMarkPrice
            | CoinPrice | AllCoinPrice => &[1000, 3000],
            _ => &[],
        }
    }

    pub(super) fn default_book_level(self) -> Option<u64> {
        match self {
            Self::L2Book => Some(20),
            Self::L4Book => Some(10),
            _ => None,
        }
    }
}

/// A subscription request with validated channel parameters.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Subscription {
    pub channel: Channel,
    #[serde(flatten)]
    pub(super) params: Map<String, Value>,
}

impl Subscription {
    /// Build a request from raw gateway parameters. A named list can contain at most 1,000 targets.
    pub fn new(channel: Channel, params: Map<String, Value>) -> Result<Self> {
        let request = Self { channel, params };
        request.validate()?;
        Ok(request)
    }

    pub(super) fn validate(&self) -> Result<()> {
        if self.params.contains_key("channel") {
            return Err(invalid(
                "channel belongs outside the subscription parameters",
            ));
        }
        if self.params.contains_key("accountId") {
            return Err(invalid("use accountID instead of accountId"));
        }

        self.validate_names()?;
        self.validate_symbol()?;
        self.validate_account_params()?;
        self.validate_channel_options()
    }

    pub(super) fn encode_subscribe_command(&self) -> Result<String> {
        #[derive(Serialize)]
        struct Command<'a> {
            op: &'static str,
            params: &'a Subscription,
        }

        let command = serde_json::to_string(&Command {
            op: "subscribe",
            params: self,
        })
        .map_err(|error| invalid(format!("cannot encode subscribe command: {error}")))?;
        if command.len() > MAX_COMMAND_BYTES {
            return Err(invalid(format!(
                "subscribe command exceeds {MAX_COMMAND_BYTES} bytes"
            )));
        }
        Ok(command)
    }

    /// Subscribe to tickers for the given symbols.
    pub fn tickers(symbols: &[&str]) -> Result<Self> {
        Self::list(Channel::Ticker, "symbols", symbols)
    }

    /// Subscribe to mini tickers for the given symbols.
    pub fn mini_tickers(symbols: &[&str]) -> Result<Self> {
        Self::list(Channel::MiniTicker, "symbols", symbols)
    }

    /// Subscribe to best bid and ask updates for the given symbols.
    pub fn book_tickers(symbols: &[&str]) -> Result<Self> {
        Self::list(Channel::BookTicker, "symbols", symbols)
    }

    /// Subscribe to mark prices for the given perpetual symbols.
    pub fn mark_prices(symbols: &[&str]) -> Result<Self> {
        Self::list(Channel::MarkPrice, "symbols", symbols)
    }

    /// Subscribe to coin prices for the given coins on the perpetual market.
    pub fn coin_prices(coins: &[&str]) -> Result<Self> {
        Self::list(Channel::CoinPrice, "coins", coins)
    }

    /// Subscribe to trades for the given symbols.
    pub fn trades(symbols: &[&str]) -> Result<Self> {
        Self::list(Channel::Trade, "symbols", symbols)
    }

    /// Subscribe to tickers for all symbols.
    pub fn all_tickers() -> Result<Self> {
        Self::all(Channel::AllTicker)
    }

    /// Subscribe to mini tickers for all symbols.
    pub fn all_mini_tickers() -> Result<Self> {
        Self::all(Channel::AllMiniTicker)
    }

    /// Subscribe to best bid and ask updates for all symbols.
    pub fn all_book_tickers() -> Result<Self> {
        Self::all(Channel::AllBookTicker)
    }

    /// Subscribe to mark prices for all perpetual symbols.
    pub fn all_mark_prices() -> Result<Self> {
        Self::all(Channel::AllMarkPrice)
    }

    /// Subscribe to all coin prices on the perpetual market.
    pub fn all_coin_prices() -> Result<Self> {
        Self::all(Channel::AllCoinPrice)
    }

    /// Subscribe to L2 snapshots at the gateway's default depth and tick size.
    pub fn l2_book(symbol: &str) -> Result<Self> {
        Self::l2_book_with_options(symbol, None, None)
    }

    /// Subscribe to L2 snapshots at 20 levels, with optional tick size aggregation.
    pub fn l2_book_with_options(
        symbol: &str,
        level: Option<u32>,
        tick_size: Option<Decimal>,
    ) -> Result<Self> {
        Self::build(
            Channel::L2Book,
            [
                ("symbol", json!(symbol)),
                ("level", json!(level)),
                (
                    "tickSize",
                    json!(tick_size.map(|tick| tick.normalize().to_string())),
                ),
            ],
        )
    }

    /// Subscribe to L4 snapshots and updates at 10, 20, 100, 500, or 1000 levels.
    /// The default is 10.
    pub fn l4_book(symbol: &str, level: Option<u32>) -> Result<Self> {
        Self::build(
            Channel::L4Book,
            [("symbol", json!(symbol)), ("level", json!(level))],
        )
    }

    /// Subscribe to candles for a symbol at a gateway-supported interval.
    pub fn candles(symbol: &str, interval: &str) -> Result<Self> {
        Self::build(
            Channel::Candle,
            [("symbol", json!(symbol)), ("interval", json!(interval))],
        )
    }

    /// Subscribe to account state with the gateway's default or a push interval of
    /// `"500ms"`, `"1000ms"`, or `"3000ms"`.
    pub fn account_state(
        user: Address,
        account_id: Option<u64>,
        push_interval: Option<&str>,
    ) -> Result<Self> {
        Self::account(
            Channel::AccountState,
            user,
            account_id,
            [("pushInterval", json!(push_interval))],
        )
    }

    /// Subscribe to updates for the selected account or the user's primary account.
    pub fn account_updates(user: Address, account_id: Option<u64>) -> Result<Self> {
        Self::account(Channel::AccountUpdate, user, account_id, [])
    }

    /// Subscribe to account order updates. Omitted and empty symbol lists are unfiltered.
    pub fn account_order_updates(
        user: Address,
        account_id: Option<u64>,
        symbols: Option<&[&str]>,
    ) -> Result<Self> {
        Self::account_list(Channel::AccountOrderUpdate, user, account_id, symbols)
    }

    /// Subscribe to account trades. Omitted and empty symbol lists are unfiltered.
    pub fn account_trades(
        user: Address,
        account_id: Option<u64>,
        symbols: Option<&[&str]>,
    ) -> Result<Self> {
        Self::account_list(Channel::AccountTrade, user, account_id, symbols)
    }

    /// Subscribe to events for a perpetual account.
    pub fn account_events(user: Address, account_id: Option<u64>) -> Result<Self> {
        Self::account(Channel::AccountEvent, user, account_id, [])
    }

    /// Configure the gateway push cadence for channels that support `pushInterval`.
    pub fn with_push_interval(mut self, interval: &str) -> Result<Self> {
        if self.channel.push_intervals().is_empty() {
            return Err(invalid(
                "pushInterval is not supported for this subscription channel",
            ));
        }
        self.params.insert("pushInterval".into(), json!(interval));
        self.validate()?;
        Ok(self)
    }

    fn list(channel: Channel, field: &'static str, names: &[&str]) -> Result<Self> {
        validate_target_count(field, names.len())?;
        Self::build(channel, [(field, json!(names))])
    }

    fn all(channel: Channel) -> Result<Self> {
        Self::new(channel, Map::new())
    }

    fn account_list(
        channel: Channel,
        user: Address,
        account_id: Option<u64>,
        symbols: Option<&[&str]>,
    ) -> Result<Self> {
        validate_target_count("symbols", symbols.unwrap_or_default().len())?;
        Self::account(channel, user, account_id, [("symbols", json!(symbols))])
    }

    fn account(
        channel: Channel,
        user: Address,
        account_id: Option<u64>,
        extra: impl IntoIterator<Item = (&'static str, Value)>,
    ) -> Result<Self> {
        Self::build(
            channel,
            [("user", json!(user)), ("accountID", json!(account_id))]
                .into_iter()
                .chain(extra),
        )
    }

    fn build(
        channel: Channel,
        params: impl IntoIterator<Item = (&'static str, Value)>,
    ) -> Result<Self> {
        Self::new(
            channel,
            params
                .into_iter()
                .filter(|(_, value)| !value.is_null())
                .map(|(name, value)| (name.into(), value))
                .collect(),
        )
    }

    fn validate_names(&self) -> Result<()> {
        let Some((list, singular)) = self.channel.list_fields() else {
            return Ok(());
        };
        if self.params.contains_key(singular) {
            return Err(invalid(format!(
                "use {list} instead of {singular} for this channel"
            )));
        }

        let optional = self.channel.is_account();
        let names = self.params.get(list).filter(|value| !value.is_null());
        // Both gateways treat missing, null and empty account filters as unfiltered.
        if optional && names.is_none() {
            return Ok(());
        }
        let invalid_names = || invalid(format!("{list} must contain unique, nonempty strings"));
        let names = names.and_then(Value::as_array).ok_or_else(invalid_names)?;
        validate_target_count(list, names.len())?;

        let mut seen = HashSet::with_capacity(names.len());
        if (!optional && names.is_empty())
            || names.iter().any(|name| {
                name.as_str()
                    .is_none_or(|name| name.trim().is_empty() || !seen.insert(name))
            })
        {
            return Err(invalid_names());
        }
        Ok(())
    }

    fn validate_symbol(&self) -> Result<()> {
        if !self.channel.has_single_symbol() {
            return Ok(());
        }
        if self.params.contains_key("symbols") {
            return Err(invalid("use symbol instead of symbols for this channel"));
        }
        if self
            .params
            .get("symbol")
            .and_then(Value::as_str)
            .is_none_or(|symbol| symbol.trim().is_empty())
        {
            return Err(invalid("subscription requires a symbol"));
        }
        Ok(())
    }

    fn validate_account_params(&self) -> Result<()> {
        if !self.channel.is_account() {
            return Ok(());
        }
        if self
            .params
            .get("user")
            .and_then(Value::as_str)
            .is_none_or(|user| {
                !(user.starts_with("0x") || user.starts_with("0X"))
                    || user.parse::<Address>().is_err()
            })
        {
            return Err(invalid(
                "account subscription requires a valid user address",
            ));
        }
        if self
            .params
            .get("accountID")
            .is_some_and(|id| !id.is_null() && !id.is_u64())
        {
            return Err(invalid("accountID must be an unsigned 64-bit integer"));
        }
        Ok(())
    }

    fn validate_channel_options(&self) -> Result<()> {
        let option = |field: &str| self.params.get(field).filter(|value| !value.is_null());
        match self.channel {
            Channel::Candle => {
                if self
                    .params
                    .get("interval")
                    .and_then(Value::as_str)
                    .and_then(canonical_interval)
                    .is_none()
                {
                    return Err(invalid("unsupported candle interval"));
                }
            }
            Channel::L2Book => {
                // The gateway serves a fixed depth and checks the tick against the symbol's base tick.
                if option("level")
                    .is_some_and(|level| level.as_u64() != self.channel.default_book_level())
                    || option("tickSize").is_some_and(|tick| parse_positive_decimal(tick).is_none())
                {
                    return Err(invalid(
                        "L2 book requires level 20 and a positive tick size when specified",
                    ));
                }
            }
            Channel::L4Book => {
                // The gateway offers discrete L4 depths, defaulting to 10 when omitted.
                if option("level").is_some_and(|level| {
                    !matches!(level.as_u64(), Some(10 | 20 | 100 | 500 | 1000))
                }) {
                    return Err(invalid("invalid L4 book level"));
                }
            }
            _ => {}
        }
        let intervals = self.channel.push_intervals();
        if !intervals.is_empty()
            && option("pushInterval").is_some_and(|value| {
                parse_push_interval_ms(value).is_none_or(|ms| !intervals.contains(&ms))
            })
        {
            return Err(invalid("invalid pushInterval for subscription channel"));
        }
        Ok(())
    }
}

fn validate_target_count(field: &str, count: usize) -> Result<()> {
    if count > MAX_TARGETS {
        return Err(invalid(format!(
            "{field} may contain at most {MAX_TARGETS} targets"
        )));
    }
    Ok(())
}

pub(super) fn parse_push_interval_ms(value: &Value) -> Option<u64> {
    value.as_str()?.strip_suffix("ms")?.parse().ok()
}

pub(super) fn parse_positive_decimal(value: &Value) -> Option<Decimal> {
    // The gateway accepts quoted decimals and JSON numbers, including scientific notation.
    let raw = match value {
        Value::String(raw) => raw,
        Value::Number(value) => value.as_str(),
        _ => return None,
    };
    Decimal::from_str_exact(raw)
        .or_else(|_| Decimal::from_scientific(raw))
        .ok()
        .filter(|tick| *tick > Decimal::ZERO)
}

pub(super) fn canonical_interval(interval: &str) -> Option<&str> {
    // Only the gateway's daily and weekly aliases fold case. 1M is a month, while 1m is a minute.
    match interval {
        "1D" => Some("1d"),
        "3D" => Some("3d"),
        "1W" => Some("1w"),
        "1m" | "3m" | "5m" | "15m" | "30m" | "1h" | "2h" | "4h" | "6h" | "8h" | "12h" | "1d"
        | "3d" | "1w" | "1M" => Some(interval),
        _ => None,
    }
}

pub(super) fn invalid(reason: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidInput, reason)
}
