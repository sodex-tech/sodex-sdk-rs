# Clients and networks

Choose the network once at application startup. Both the SDK and the CLI default to mainnet. The Trading and ValueChain write examples select testnet explicitly. Use `TradingClient::testnet()` for those markets and `NetworkConfig::new(Network::Testnet)` for their streams and RPC calls. A symbol ID, account ID or token address obtained on one network must be resolved again on the other.

| Feature | Enables |
| --- | --- |
| No default features | Offline Trading action preparation and signing types |
| `http` (default) | Trading REST and the Mirror, Wealth, Rewards and Relayer clients |
| `ws` (default) | Trading WebSocket subscriptions and market-specific decoding |
| `evm` (opt-in) | ValueChain RPC, transactions, ERC-20 calls and Vault bindings |

Use `TradingClient::mainnet()` or `TradingClient::new(config)` for REST. Pass the same configuration to `EventStream::subscribe` when combining a snapshot with live events. Product clients in 0.1.0 target the mainnet gateway. For local contract tests, override the appropriate gateway, WebSocket or RPC URL on the configuration.

Construct long-lived clients at startup. If injecting an HTTP client for signed writes, disable automatic retries and redirects. Clone a shared `EvmClient` when sending concurrently from one wallet so the sends share nonce state. Call `check_chain_id()` before using a custom RPC for a transaction. See [ValueChain](../guides/valuechain.md).
