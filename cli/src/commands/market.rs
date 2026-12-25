use super::map_variants;
use super::{
    account::{self, AccountData, History},
    orders, strategies,
};

use clap::{Args, Subcommand, ValueEnum};
use serde_json::{Map, Value, json};
use sodex_sdk::trading::ws::{Channel, Event, EventStream, Subscription};
use sodex_sdk::trading::{HistoryQuery, MarketQuery, TradingClient};
use sodex_sdk::{Address, Error, ErrorKind, Market, NetworkConfig, Result};
use std::{
    io::{self, Write as _},
    time::Duration,
};

#[derive(Subcommand)]
pub enum Gateway {
    /// Read the gateway clock in Unix milliseconds.
    Time,
    /// Read the global trading status.
    Status,
    /// Read the weekly trading sessions for a market code.
    TradingHours {
        market: String,
        #[arg(long)]
        timestamp: u64,
    },
    /// Read the next eligible vault trading day for a coin.
    NextTradingDay {
        coin: String,
        #[arg(long)]
        timestamp: u64,
    },
}

#[derive(Subcommand)]
pub enum Trading {
    /// List market names and trading rules.
    Markets {
        #[arg(long)]
        symbol: Option<String>,
    },
    /// Read an order book snapshot with bid and ask depth.
    Book {
        symbol: String,
        /// Requested depth (1 to 1000).
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Read market candles.
    Candles {
        symbol: String,
        #[arg(long)]
        interval: String,
        #[command(flatten)]
        window: HistoryWindow,
    },
    /// Read recent public trades.
    Trades {
        symbol: String,
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Read ticker, coin or mark price data.
    Data {
        #[arg(value_enum)]
        kind: MarketData,
        #[arg(long)]
        filter: Option<String>,
    },
    /// Query a wallet's trading account state or history.
    Account {
        address: Address,
        #[arg(value_enum)]
        kind: AccountData,
        #[command(flatten)]
        history: History,
    },
    /// Manage a Spot or Perps order.
    Order {
        #[command(subcommand)]
        command: orders::Order,
    },
    /// Batch orders, positions, and scheduled trading strategies.
    Advanced {
        #[command(subcommand)]
        command: strategies::Advanced,
    },
    /// Subscribe to a Trading WebSocket channel and emit JSON Lines.
    Stream {
        #[arg(value_enum)]
        channel: StreamChannel,
        /// Channel parameters from the API reference, without the channel field.
        #[arg(long, default_value = "{}")]
        params: MapArg,
        #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
        count: Option<u64>,
        #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
        seconds: Option<u64>,
    },
}

#[derive(Clone)]
pub struct MapArg(Map<String, Value>);

impl std::str::FromStr for MapArg {
    type Err = serde_json::Error;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        serde_json::from_str(s).map(Self)
    }
}

#[derive(Args)]
pub struct HistoryWindow {
    #[arg(long)]
    limit: Option<u32>,
    #[arg(long)]
    start_time: Option<u64>,
    #[arg(long)]
    end_time: Option<u64>,
}

impl HistoryWindow {
    pub(super) fn query(&self) -> HistoryQuery<'_> {
        HistoryQuery {
            limit: self.limit,
            start_time: self.start_time,
            end_time: self.end_time,
            ..HistoryQuery::default()
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub enum MarketData {
    Coins,
    Tickers,
    MiniTickers,
    BookTickers,
    MarkPrices,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum StreamChannel {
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

pub async fn gateway(config: NetworkConfig, command: Gateway) -> Result<Value> {
    let client = TradingClient::new(config)?;
    Ok(match command {
        Gateway::Time => json!(client.server_time().await?),
        Gateway::Status => json!(client.trading_status().await?),
        Gateway::TradingHours { market, timestamp } => {
            json!(client.trading_hours(&market, timestamp).await?)
        }
        Gateway::NextTradingDay { coin, timestamp } => {
            json!(client.next_trading_day(&coin, timestamp).await?)
        }
    })
}

pub async fn trading(
    config: NetworkConfig,
    market: Market,
    command: Trading,
) -> Result<Option<Value>> {
    if let Trading::Stream {
        channel,
        params,
        count,
        seconds,
    } = command
    {
        let request = Subscription::new(channel.into(), params.0)?;
        stream(
            EventStream::subscribe(&config, market, request)?,
            count,
            seconds,
        )
        .await?;
        return Ok(None);
    }

    let client = TradingClient::new(config)?;
    let result = match command {
        Trading::Markets { symbol } => client.symbols_json(market, symbol.as_deref()).await?,
        Trading::Book { symbol, limit } => {
            let book = client.order_book(market, &symbol, limit).await?;
            json!({"symbol":symbol, "best_bid":book.best_bid(), "best_ask":book.best_ask(), "book":book})
        }
        Trading::Candles {
            symbol,
            interval,
            window,
        } => {
            client
                .candles_json(market, &symbol, &interval, &window.query())
                .await?
        }
        Trading::Trades { symbol, limit } => {
            client.recent_trades_json(market, &symbol, limit).await?
        }
        Trading::Data { kind, filter } => {
            client
                .market_data_json(market, kind.into(), filter.as_deref())
                .await?
        }
        Trading::Account {
            address,
            kind,
            history,
        } => account::query(&client, market, address, kind, &history).await?,
        Trading::Order { command } => orders::run(&client, market, command).await?,
        Trading::Advanced { command } => strategies::run(&client, market, command).await?,
        Trading::Stream { .. } => unreachable!("handled before creating the HTTP client"),
    };
    Ok(Some(result))
}

async fn stream(mut stream: EventStream, count: Option<u64>, seconds: Option<u64>) -> Result<()> {
    let connected = std::cell::Cell::new(false);
    let collect = async {
        let mut remaining = count;
        while let Some(event) = stream.next().await {
            if let Event::Error { error } = event {
                return Err(error);
            }
            if matches!(event, Event::Connected | Event::Recovered) {
                connected.set(true);
            }
            let data = matches!(event, Event::Data { .. });
            if let Err(error) = writeln!(io::stdout().lock(), "{}", json!(event)) {
                if error.kind() == io::ErrorKind::BrokenPipe {
                    return Ok(());
                }
                return Err(Error::new(
                    ErrorKind::MissingConfiguration,
                    format!("cannot write to stdout: {error}"),
                ));
            }
            if data && let Some(remaining) = &mut remaining {
                *remaining -= 1;
                if *remaining == 0 {
                    return Ok(());
                }
            }
        }
        Err(Error::new(ErrorKind::ConnectionFailed, "stream ended"))
    };

    let deadline = async {
        match seconds {
            Some(seconds) => tokio::time::sleep(Duration::from_secs(seconds)).await,
            None => std::future::pending::<()>().await,
        }
    };
    let result = tokio::select! {
        result = collect => result,
        () = deadline => {
            if connected.get() {
                Ok(())
            } else {
                Err(Error::new(ErrorKind::ConnectionFailed, "deadline reached before the stream connected"))
            }
        },
        result = tokio::signal::ctrl_c() => result.map_err(|error| Error::new(ErrorKind::MissingConfiguration, error.to_string())),
    };
    stream.close().await;
    result
}

map_variants!(
    MarketData,
    MarketQuery,
    Coins,
    Tickers,
    MiniTickers,
    BookTickers,
    MarkPrices
);

map_variants!(
    StreamChannel,
    Channel,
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
    AccountEvent
);
