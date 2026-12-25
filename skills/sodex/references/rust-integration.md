# Rust integration

Use the version in the consumer's Cargo manifest. The SDK defaults to Trading HTTP and WS, and the `evm` feature provides an Alloy provider. To keep a consumer smaller, disable default features and select the transports the application uses.

In SDK 0.1.0, `Network::default()` and `NetworkConfig::default()` select mainnet. Use `NetworkConfig::new(Network::Testnet)` for testnet. The CLI also defaults to mainnet, so pass `--network` explicitly when matching an SDK request.

The repository's `examples/trading/book.rs` starts with `TradingClient::testnet()?`, selects a trading market from `perps_symbols(None)` and reads five levels with `order_book`. The SDK constructs the HTTP client. `examples/streams/subscribe.rs` demonstrates a bounded Tokio subscription and awaits `close()` to end the worker.

Trading write clients build an immutable prepared action from a request and market metadata. Inspect `preview()` before signing when the task calls for a preview. For submission, pass the application's Alloy signer to `TradingClient::submit` and retain the client order ID. The SDK shares a nonce counter for each signing address within the process. Use separate credentials or external coordination across processes.

For a combined project, enable `http` for Mirror, Wealth, Relayer and Rewards and `evm` for chain calls. Route Wealth funds by their current contract metadata. A batch response retains distinct accepted, rejected and unknown statuses. Preserve its item references, especially when events must be reconciled after reconnect.

For Builder Code, see `examples/builder/` in the SDK repository. Use `OrderRequest::prepare_with_builder` with a numeric builder account ID and a fee in tenths of a basis point. Reconcile the approval separately in both markets and inspect the actual builder fee on a fill.

Use the [runnable example index](../../../examples/README.md) in a repository checkout for arguments and feature flags. Write previews need no key. Use a named Foundry wallet with `--submit --keystore NAME` for testnet submission. For an uncertain order, use `order_lifecycle reconcile` with its original reference. Use `reconcile_builder_fees` for fee attribution and `wealth_builder_preview` for direct escrow vault fee simulation.
