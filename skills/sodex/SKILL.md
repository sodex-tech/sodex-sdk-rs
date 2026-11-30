---
name: sodex
description: Query SoDEX markets or accounts, subscribe to Trading streams, preview or execute SoDEX orders, set up a local SoDEX wallet, revoke trading keys, inspect ValueChain, diagnose endpoints, or integrate the SoDEX Rust SDK.
---

Use the installed `sodex --help` to discover commands. Preserve the user's network, market and account context. Use JSON for one-shot programmatic output and JSON Lines for subscriptions.

- For a current quote, historical trades, or continuous market or account updates, read [markets and streams](references/markets-and-streams.md).
- For wallet setup, account identity, order preview, submission, cancellation, or timeout recovery, read [trading](references/trading.md). Use `--dry-run` when the request is to preview. With an unknown write outcome, keep its reference and look up the state before deciding how to proceed.
- For Trading transfers, ValueChain deposits, or external deposits and withdrawals, read [asset transfers](references/asset-transfers.md).

- For ValueChain calls, fund discovery, Vault actions, or Relayer status, read [EVM and Wealth](references/evm-and-wealth.md). For wallet rewards and point queries, use the installed `sodex rewards --help`.

- For a Rust integration, read [Rust integration](references/rust-integration.md) and use examples for the version the project depends on.
- For failed configuration or connections, run the specific diagnostic. `sodex check` probes public Trading endpoints and `sodex check evm` verifies the selected ValueChain RPC chain ID.
