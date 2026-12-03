# Contributing

Use Rust 1.94.1 or newer. The SDK lives under `src/` and the executable in `cli/` calls the SDK. Keep transport helpers private and list public re-exports explicitly.

| Change | Location |
| --- | --- |
| Trading query or submission | `src/trading/client/` by market, account, user, or submission |
| Trading request, validation, or preparation | `src/trading/actions/` by order, strategy, risk, authorization, or transfer |
| Trading response model | REST models in `src/trading/models/rest/`, snapshots in `src/trading/models/snapshot.rs`, and WebSocket messages in `src/trading/ws/` |
| Product API | Client in `src/<product>/mod.rs` and protocol models in `types.rs` or `types/` grouped by domain |
| CLI | Command parsing and execution in `cli/src/commands/` and rendering in `cli/src/output/` |

Keep the public product `types` entry point and the Trading compatibility paths when moving definitions. Give new queries a typed method as the primary entry point. Use the `_json` suffix for a raw gateway payload and link existing compatibility methods to the typed API in rustdoc. Use the typed method from new CLI commands unless their output contract preserves the raw payload. Use captured wire fixtures for commands whose JSON output promises raw gateway data.

When changing a read endpoint, verify the route and response fields against the public API documentation and a public gateway response. Capture a fixture that retains the wire field names, decimal representations and optional fields relevant to the change. Include the network and source of the fixture in the pull request. Keep the typed API and CLI JSON path covered where the CLI preserves the raw response.

Exercise each new Trading read route through the public SDK against a loopback Gateway, as in [the read contract tests](tests/trading_read_contracts.rs). Assert the method, market path, query parameters, and a distinctive decoded field from a captured response. Include a business rejection and an incompatible success payload when introducing a decoder.

```sh
cargo test --locked -p sodex-sdk --features http --test trading_read_contracts
```

## Change trading actions

An exchange action’s `ActionKind` maps to its signed name and HTTP route through exhaustive matches in `src/trading/actions/kind.rs`. Add the action’s validation and preparation in its domain module, then check the signature vector and HTTP request through the SDK. The typed wire bodies in `src/trading/actions/orders/batch.rs` serve both individual and batched requests. Keep field names, order, omission and decimal strings compatible with the Gateway's signing bytes. Derive account/symbol validation and receipt references from the prepared action's protocol data. Choose a receipt rule in the exhaustive action match in `src/trading/client/receipts.rs`, including actions that only inspect the envelope. The preview is for display. When adding a request shape, extend the wire-byte and preview-independence tests before changing CLI output.

## Workspace checks

Run the workspace checks before submitting a change.

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-features --all-targets -- -D warnings
cargo test --locked --workspace --all-features --all-targets
cargo test --locked --workspace --all-features --doc
cargo check --locked -p sodex-sdk --no-default-features
for feature in http ws evm; do
  cargo check --locked -p sodex-sdk --no-default-features --features "$feature"
done
```

Use testnet for live development and specify the network in examples that compare the CLI with Rust. Tests run locally with public fixtures or loopback mocks and need no signing keys.

## Publishing a release

Both crates inherit the public repository URL from `[workspace.package]`. Before publishing, confirm CI passed the workspace advisory check and built both release archives. CI checks their file lists for the licenses, READMEs, SDK ABI, Skill and example, and CLI output contract and entry point. Review the full lists with `cargo package --locked --allow-dirty --list -p sodex-sdk` and the equivalent command for `sodex-cli`. Keep the SDK examples and the complete `skills/sodex/` directory in the SDK package. The advisory check also runs weekly.

Publish `sodex-sdk` first. Once its version resolves in the crates.io index, publish `sodex-cli` and verify installation of the released CLI and Skill in a clean environment.
