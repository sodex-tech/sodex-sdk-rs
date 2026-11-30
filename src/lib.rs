//! SoDEX trading and ValueChain SDK.
//!
//! The `http` feature includes Trading REST and the Mirror, Wealth, Rewards and Relayer clients.
//! `ws` includes Trading subscriptions. Both features are enabled by default. Enable `evm`
//! for ValueChain providers, transactions and contract bindings.
//!
//! [`NetworkConfig::default`] selects mainnet. The CLI also defaults to mainnet. Select testnet explicitly in both clients.
//! Market and account snapshots are read independently of signing and order submission.
#![cfg_attr(
    feature = "http",
    doc = r#"
## Read a testnet perpetual market

```no_run
use sodex_sdk::{Market, trading::TradingClient};

#[tokio::main(flavor = "current_thread")]
async fn main() -> sodex_sdk::Result<()> {
    let client = TradingClient::testnet()?;
    let tickers = client.perps_tickers(Some("BTC-USD")).await?;
    let book = client.order_book(Market::Perps, "BTC-USD", Some(5)).await?;
    for ticker in tickers {
        println!("mark price {}", ticker.mark_price);
    }
    println!("best bid {:?}", book.best_bid());
    Ok(())
}
```

## Place a perpetual order

```no_run
use sodex_sdk::{
    Decimal, Result,
    trading::{
        TradingClient,
        signing::Signer,
        trader::{Order, OrderReceipt, Side},
    },
};

async fn place_bid(
    client: &TradingClient,
    account_id: u64,
    signer: &impl Signer,
    symbol: &str,
    price: Decimal,
    quantity: Decimal,
) -> Result<OrderReceipt> {
    client
        .trader(account_id, signer)
        .perps()
        .place_order(symbol, Order::post_only(Side::Buy, price, quantity))
        .await
}
```

Use [`TradingClient::mainnet`](trading::TradingClient::mainnet) for mainnet,
or pass a [`NetworkConfig`] to customize endpoints. Trading wire responses are
organized under [`trading::models`].
"#
)]
pub use alloy::primitives::{Address, B256, U256};
pub use rust_decimal::Decimal;

pub mod error;
pub mod network;
mod serde_helpers;
pub mod trading;

#[cfg(feature = "evm")]
pub mod evm;
#[cfg(any(feature = "http", feature = "evm"))]
mod transport;

#[cfg(feature = "http")]
pub mod mirror;
#[cfg(feature = "http")]
pub mod relayer;
#[cfg(feature = "http")]
pub mod rewards;
#[cfg(feature = "http")]
pub mod wealth;

pub use error::{Error, ErrorKind, Result};
pub use network::{Market, Network, NetworkConfig};
