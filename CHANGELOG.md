# Changelog

## 0.1.0

- Trading REST and WebSocket, signing and order lifecycle, ValueChain RPC and contract workflows, and product discovery and previews.
- `sodex` CLI with wallet-free diagnostics, Foundry keystores, dry runs, lookup references and JSON or JSON Lines output. One `sodex` Skill with task references.
- The SDK and CLI default to mainnet. Use `TradingClient::testnet()` or `sodex --network testnet` for testnet. Typed Rust reads for market data, accounts and commonly used product responses, alongside compatibility methods that return gateway JSON.
- Market-bound WebSocket decoding through `EventStream::next_typed()`. Trading and Wealth core read methods expose explicit raw JSON accessors.
- ValueChain transactions reserve their nonce at dispatch, allowing the next send to reuse the nonce after a signing failure. Trading strategy cancellations verify the prepared order ID independently of the preview.
- Market listings retain gateway metadata. Terminal views show full depth, Unix millisecond timestamps, and distinguish disabled upper bounds from numeric zero.

See the [release notes](docs/releases/0.1.0.md) for supported workflows and mainnet limitations.
