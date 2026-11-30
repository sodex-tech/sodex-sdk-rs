# SoDEX CLI

From the source workspace, run `cargo install --locked --path cli`. Once version 0.1.0 is available on crates.io, run `cargo install --locked sodex-cli --version 0.1.0`. Rust 1.94.1 or later is required. Run `sodex --help` and the help for each subcommand. The default network is mainnet. Use `--network testnet` for testnet.

Public requests use no wallet. Encrypted keystore commands prompt locally. Signed operations can be previewed with `--dry-run` where shown in command help. The SDK owns request validation, signing and transport.

Use `--format json` for a single machine-readable response or `--format jsonl` for a stream. See the [CLI output contract](OUTPUT.md) for exit status, batch outcomes and recovery after an uncertain submission. The source workspace includes the `sodex` Skill and its task references in `skills/sodex/`. [SoDEX API reference](https://docs.sodex.com/for-developers/api-reference)
