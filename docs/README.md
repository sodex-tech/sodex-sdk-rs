# Rust integration handbook

Choose the client that owns the state you want to read or change. A wallet can hold assets on ValueChain, have separate Spot and Perps balances, and own fund shares. Each has its own query and settlement rules. For installation and a first testnet query, start with the [quickstart](../README.md).

| I want to… | Rust entry point | Cargo features | Guide |
| --- | --- | --- | --- |
| Find a tradable symbol and its order limits | `TradingClient` | `http` | [Market data](guides/market-data.md) |
| Place an order and determine its final state | `OrderRequest`, `TradingClient` | `http` for submission | [Order lifecycle](guides/order-lifecycle.md) |
| Attribute an order and reconcile Builder revenue | `BuilderApproval`, `TradingClient` | `http` | [Builder Code](guides/builder-code.md) |
| Observe fills and recover after a disconnect | `EventStream`, `TradingClient` | `ws`, `http` | [Account streams](guides/account-streams.md) |
| Read a token balance or confirm a transaction | `EvmClient` | `evm` | [ValueChain](guides/valuechain.md) |
| Move funds between accounts or chains | `TradingClient`, `EvmClient`, `MirrorClient` | `http` and/or `evm` by route | [Asset transfers](guides/asset-transfers.md) |
| Inspect a portfolio, deposit route, reward or sponsored transaction | `WealthClient`, `MirrorClient`, `RewardsClient`, `RelayerClient` | `http`; add `evm` for Vault simulation | [Product queries](guides/product-queries.md) |

Before integrating writes, choose the [client and network](concepts/clients-and-networks.md) and identify the [account and signer](concepts/accounts-and-signing.md). If a call fails, use the [recovery reference](reference/errors-and-recovery.md) to decide what to look up.

For exact method signatures run `cargo doc --locked -p sodex-sdk --all-features --open` in the workspace. For executable commands and positional arguments, use the [examples index](../examples/README.md). The [0.1.0 release notes](releases/0.1.0.md) identify workflows that have only been simulated.
