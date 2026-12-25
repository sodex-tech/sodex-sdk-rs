# SoDEX Rust SDK and CLI

The Rust crate exposes SoDEX Trading and ValueChain APIs. The `sodex` terminal command uses the same SDK. Both default to mainnet. This guide uses testnet for its first queries and order preview.

- [Rust integration handbook](docs/README.md)
- [Rust examples, including Builder Code](examples/README.md)
- [CLI output for scripts and agents](https://github.com/sodex-tech/sodex-sdk-rs/blob/main/cli/OUTPUT.md)
- [Install the SoDEX Skill](skills/README.md)
- [0.1.0 release scope and limitations](docs/releases/0.1.0.md)

## Read a testnet order book

Install the CLI from the workspace. Public queries work without an account or wallet.

```sh
cargo install --locked --path cli
sodex --network testnet check
sodex --network testnet perps markets
sodex --network testnet perps book '<MARKET_NAME>' --limit 5
sodex --network testnet check evm
```

Replace `<MARKET_NAME>` with a market name from the second command. The table shows the available bid and ask levels returned for the requested depth, best price first on each side. In JSON, `data.book.bids` and `data.book.asks` contain the levels, and `data.best_bid` and `data.best_ask` contain the top levels or `null` for an empty side.

Use `--format json` for single responses. For live updates, provide a market name in the subscription parameters and choose a stopping condition.

```sh
sodex --network testnet perps stream l2-book --params '{"symbol":"<MARKET_NAME>"}' --count 1 --format jsonl
```

See the [CLI output contract](https://github.com/sodex-tech/sodex-sdk-rs/blob/main/cli/OUTPUT.md).

## Read the same data from Rust

The CLI defaults to mainnet. Use `--network testnet` to match the Rust example below. `TradingClient::mainnet()`, `Network::default()` and `NetworkConfig::default()` select mainnet. The constructors set up the HTTP client, including its timeouts.

```rust
use sodex_sdk::{Market, trading::TradingClient};

#[tokio::main(flavor = "current_thread")]
async fn main() -> sodex_sdk::Result<()> {
    let client = TradingClient::testnet()?;
    let markets = client.perps_symbols(None).await?;
    let quotes = client.perps_tickers(Some("BTC-USD")).await?;
    let book = client.order_book(Market::Perps, "BTC-USD", Some(5)).await?;
    println!("{} markets, mark price {:?}, best bid {:?}",
        markets.len(), quotes.first().map(|quote| quote.mark_price), book.best_bid());
    Ok(())
}
```

```sh
cargo run --locked --example book
cargo run --locked --example subscribe -- '<MARKET_NAME>'
```

Use `market_candles()` and `market_trades()` for typed Trading history, and `WealthClient::fund_summaries()` for typed funds. The corresponding `candles_json()`, `recent_trades_json()` and `funds_json()` methods preserve the gateway fields. For WebSocket subscriptions, `EventStream::next_typed()` decodes each payload using the market chosen at subscribe time and also delivers connection, recovery and gap events. Use `next()` for raw JSON events.

Once the SDK is published to crates.io, add it to a new project with `cargo add sodex-sdk`. To try the SDK before release or work with a local checkout, use `cargo add sodex-sdk --path /path/to/sodex-sdk-rs`.

For the example above, also add Tokio with `cargo add tokio --features macros,rt`. The SDK enables `http` and `ws` by default. Enable `evm` to use ValueChain's Alloy provider and ERC-20 bindings. See [gateway response types and contribution checks](CONTRIBUTING.md) and the [changelog](CHANGELOG.md).

Browse the [runnable examples](examples/README.md) for 34 Rust examples covering order recovery, Trading and Wealth Builder fees, strategies, streams and ValueChain workflows. Write examples accept a Foundry keystore with `--submit --keystore <name>`.

## Place an order from Rust

Bind the trading account and signer once. Use `trader_with_api_key(account_id, &agent, key_name)` for a registered API key. Limit prices and quantities use exact decimals.

```rust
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

`Order::limit` uses GTC. Use `Order::ioc` for a price-capped IOC order, `market_quantity` for base quantity, or `market_funds` for quote amount. Market orders also accept `.with_protection_price(...)`. For single Spot requests on the direct endpoint, use `place_spot_order` and `cancel_spot_order` (or `PreparedAction::into_spot_single`). Each order gets a client ID when constructed. Set `.client_id(...)` to use your own strategy reference. Persist the ID before submission when recovery across restarts matters. Check each batch outcome and reconcile an unknown write using its original references.

For perpetual stop and bracket orders, use `StopOrder::market` or `StopOrder::limit`. Set a bracket's Builder on the entry order with `.with_builder(...)`. Independent stops can use `place_stop_order_with_builder`. See the [bracket lifecycle](examples/trading/perps_bracket.rs).

High-level `Trader` order lookups and CLI order commands resolve symbols case-insensitively through the market catalog and send the canonical name. Low-level raw `TradingClient` lookups pass the supplied symbol as given. A name absent from the catalog returns an input error. A lookup using a previously resolved handle may receive a Gateway rejection after delisting. Only successful open-order and bounded history reads can yield `OrderLookup::Unconfirmed`.

The first named lookup loads the market catalog. Clones share that catalog. Use `client.refresh_instruments(market)` after a listing or rules change, then resolve a fresh handle. A handle returned by `perps.instrument(symbol)` or `client.instrument(market, symbol)` keeps its original rules and can be passed by reference to repeated operations. Use `order.prepare(account_id, &instrument)` for a signer-free preview. See the [order lifecycle](examples/trading/order_lifecycle.rs), [batch orders](examples/trading/batch_orders.rs), and [delegated trading](examples/trading/api_key_lifecycle.rs) examples.

## Preview and track an order

Select a testnet market from `perps markets` and use a price and quantity consistent with its tick, step and notional limits. Use the trading account ID returned by the account state query. The RPC chain ID, wallet address and trading account ID identify different things.

```sh
sodex --network testnet perps account '<OWNER_ADDRESS>' state
sodex --network testnet perps order place '<MARKET_NAME>' \
  --account-id '<ACCOUNT_ID>' --client-id sample-test-order \
  --side buy --price '<PRICE>' --quantity '<QUANTITY>' --dry-run
sodex --network testnet perps order get '<MARKET_NAME>' \
  --owner '<OWNER_ADDRESS>' --account-id '<ACCOUNT_ID>' --client-id sample-test-order
```

The preview performs zero signatures and writes. A prepared action can be previewed or signed directly in Rust. Actual trade submission requires an activated, funded testnet account and its master wallet or a registered API key. CLI write commands prompt for the password to the specified local keystore. Use `sodex perps order --help` for submission and cancellation options and `sodex check trading --help` for signer diagnostics.

The SDK coordinates millisecond nonces per signer address within a process. For processes sharing a signing address, reserve unique millisecond nonces in one external allocator and pass them to `TradingClient::submit_with_nonce`, `TradingClient::authorize_with_nonce`, and `TradingClient::register_api_key_with_nonce` for every write. Separate registered signing keys can each use the default allocator. When injecting a custom HTTP client, configure it without write retries or redirects. If a write returns `submission_unknown`, query by its original reference before making another trading decision.

## Local wallets

Named wallets use Foundry's encrypted keystore format and are stored in `~/.foundry/keystores/`.

```sh
sodex wallet create --name my-wallet
sodex wallet list
sodex wallet address my-wallet
cast wallet address --account my-wallet
```

Use `--keystore my-wallet` on signing commands. A wallet created with `cast wallet new my-wallet` can be used the same way. `sodex wallet import --name my-wallet` reads an existing private key from a hidden prompt. To keep a wallet outside the Foundry directory, pass a file path to `wallet create` or `wallet import` and use the same path with `--keystore`. Use `./my-wallet` to select a file from the current directory explicitly.

## Skill

Install the `skills/sodex` directory in the skill directory of your agent environment and ensure `sodex` is on PATH. The skill references the matching CLI help and the public Rust examples.

## Advanced trading

Use `sodex perps advanced place-stop BTC-USD stop.json --dry-run` to preview a mark-price-triggered order. Provide `account_id`, `side`, `reduce_only`, and a `stop` object with `client_order_id`, `stop_type` (`stop_loss` or `take_profit`), and `stop_price`. Provide `limit_price` for limit execution and `quantity` for a fixed size. An independent reduce-only stop can omit the quantity to cover the position.

Use `sodex perps advanced place-bracket BTC-USD bracket.json --dry-run` for an entry with attached exits. Provide an `entry` with the same shape as a batch placement `request`, and a `stops` array containing one or two stop objects. Attached exits default to the entry quantity when the entry specifies a quantity. The result includes the entry and each attached exit by client order ID.

Use `sodex perps advanced --help` or its Spot equivalent. A placement batch accepts a JSON array of objects with `symbol` and `request`. Each request includes the account, client reference, side, and an order object. For example, a limit order object uses `{"type":"limit","price":"50000","quantity":"0.001","time_in_force":"post_only"}`. Use symbols from the active market list and distinct client references. The placement file format is:

```json
[
  {
    "symbol": "BTC-USD",
    "request": {
      "account_id": 42,
      "client_order_id": "example-1",
      "side": "buy",
      "order": {
        "type": "limit",
        "price": "50000",
        "quantity": "0.001",
        "time_in_force": "post_only"
      },
      "reduce_only": false
    }
  }
]
```

Use the exchange's request schema for `advanced action` files. For example, a UTC daily DCA schedule at 08:00 is `{"kind":"daily","hour":8}`. Preview files before submission and read individual results for batches. Query the account's order history, positions and strategy fills through the matching market's `account` command. Account order updates can confirm a cancellation before it appears in REST history.

## Assets, research and settlement

| Workflow | CLI entry |
| --- | --- |
| Gateway clock, status, and trading sessions | `gateway time`, `gateway status`, `gateway trading-hours`, `gateway next-trading-day` |
| Trading account transfers and deposits from ValueChain | `transfer trading` and `transfer evm-deposit` |
| External chain deposit and withdrawal status or AML refund | `mirror deposit-status`, `mirror withdraw-status`, and `mirror deposit-refund` |
| Read or broadcast ValueChain transactions | `evm call`, `evm estimate-gas`, `evm broadcast`, `evm receipt` |
| Fund discovery, portfolios, and escrow Vaults | `wealth funds`, `wealth user`, `wealth vault` |
| Sponsored ValueChain submission and follow-up | `relayer submit` and `relayer status` |
| Wallet rewards and points | `rewards login`, `rewards query`, `rewards action` |

Mirror, Wealth, Relayer and Rewards use the documented mainnet gateway. For a read-only Vault check, run `sodex --network mainnet wealth vault CXMT info --format json`. It loads the current Vault and asset from the fund and reads on-chain minima in raw units. Rewards login stores the JWT in the specified private file and prints its path. Leave it out of version control.

Clone and reuse an `EvmClient` for concurrent ValueChain sends from one wallet. Each address starts at the node's pending transaction count. Signing is serialized per sender, and the SDK advances the local nonce immediately before dispatch. A signing failure leaves that nonce available. An uncertain broadcast keeps the nonce reserved. Reconcile its transaction hash before retrying. Independently constructed clients and other processes have separate state. If another writer or a dropped transaction leaves the cache stale, reconcile pending transactions before starting a fresh client. These EVM transaction counts are independent of Trading's millisecond nonces.

Prefer `--dry-run` for a requested preview. A write acknowledgement establishes submission. Use account events and balances, EVM receipts, Relayer status, or product settlement records to establish the outcome that matters for the operation.

## Rust code style

Organize each Rust module in this order. Separate sections with one blank
line. Keep related `mod` declarations on consecutive lines. Use a blank line
between distinct module groups, such as core modules and feature-gated clients.

1. Parent-module imports such as `use super::...`.
2. Current-crate imports such as `use crate::...`.
3. Standard library and external crate imports.
4. Submodule declarations such as `mod types;`.
5. Imports and re-exports from those submodules such as `use types::...` or
   `pub use types::...`.
6. Type definitions, implementations, functions, and inline module bodies.

Separate neighboring definitions and methods with one blank line. Keep
documentation comments and attributes next to the item they belong to. Keep a
local `macro_rules!` re-export after its definition so it stays in scope.

Run `cargo fmt --all` before submitting changes. Stable rustfmt preserves
existing groups and sorts imports and module declarations within a group.
Maintain the section order and blank lines as described above.
[Rustfmt configuration reference](https://raw.githubusercontent.com/rust-lang/rustfmt/master/Configurations.md#reorder_imports)
