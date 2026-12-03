# SoDEX Rust SDK examples

Run these commands from the SDK workspace. Each binary uses the public SDK. Start with `markets → book → account → order_lifecycle → account_events`. For Builder Code, start with `approve_builder_fee → order_with_builder → builder_stats`.

Replace the angle-bracket placeholders with values from the selected network. `<market>` is `spot` or `perps`. Use the exact market symbol returned by `markets`. `<account>` is a numeric trading account ID, and `<owner>` is its wallet address. Price, quantity and fee inputs use exact decimal or integer values. The combined API-key registration can also create an account-level Builder approval. To clear that approval, use the separate fee approval example with a cap of zero.

Trading and ValueChain examples explicitly select **testnet**. Builder statistics and product reads explicitly use **mainnet**. Historical order reconciliation and Builder approval checks also accept an explicit read-only `--mainnet` mode. Write examples start in preview mode. Append `--submit --keystore <name>` to execute on testnet with a cast-compatible wallet under `~/.foundry/keystores/`. Prefer `--keystore`. The password is prompted locally. The examples clear their in-memory password and private-key strings on drop. The process environment has an independent OS-managed lifetime. Without a keystore, submission reads `SODEX_PRIVATE_KEY` (delegated `api_key_lifecycle trade` reads `SODEX_API_PRIVATE_KEY`). The two flags can appear in either order after positional inputs. For an offline wallet check, run `cargo run --no-default-features --example sign_order -- --keystore <name>` and compare the recovered signer with `cast wallet address --account <name>`. For `order_with_builder`, set `SODEX_API_KEY_NAME` when the signing key is a registered API key. The preview paths never read the key.

## Trading

The order examples bind a signer with `client.trader(account_id, &signer)`, or `trader_with_api_key` for delegated trading. They reuse resolved instruments for submission and signer-free previews. For offline signing or caller-reserved nonces, see `sign_order` and the lower-level `PreparedAction` API.

All commands in this section use `http` unless the table says otherwise.

| Run | What to look for |
| --- | --- |
| `cargo run --locked --example markets` | Spot and Perps symbols, tick and step, notional limits, Perps leverage and margin tiers |
| `cargo run --locked --example book -- [<perps-symbol>]` | Up to five levels per side for an active testnet Perps market, followed by the best prices |
| `cargo run --locked --example account -- <owner> [<account>]` | Selected account, both balances, Perps positions, open orders and maker/taker fee tiers |
| `cargo run --locked --no-default-features --example sign_order` | Offline preparation, digest, signing and local address recovery with an ephemeral signer |
| `cargo run --locked --example order_lifecycle -- <market> <symbol> <owner> <account> <price> <quantity> <replacement-price>` | Post-only order and replacement preview. With `--submit`, track the original and replacement IDs, cancel a still-open order, and read its final status |
| `cargo run --locked --no-default-features --example batch_prepare` | Offline preparation of two distinct orders and inspection of the canonical batch body |
| `cargo run --locked --example batch_orders -- <market> <symbol> <owner> <account> <price-1> <price-2> <quantity>` | Inspect the two orders. On submission, inspect each result, reconcile unknowns, and batch-cancel identified open orders |
| `cargo run --locked --example api_key_lifecycle -- <owner> <account> <unique-name> <public-key-address> <expiry-ms> standard` | Master wallet registers a temporary key, checks wallet and account views in both markets, then revokes and rechecks. Replace `standard` with `builder <builder-id> <max-fee>` to use the combined Builder authorization |
| `cargo run --locked --features evm --example transfer -- <route> <owner> <coin> <amount> [<destination-token>]` | Preview, submit once, and observe the destination balance. Routes are `spot-to-perps`, `perps-to-spot` and `spot-to-evm`. The last route needs a ValueChain token address or the zero address for native value |

Perps → EVM uses two separate runs via Spot. Credit examples sample the destination before submitting and then wait for the expected balance increase. Run them on a dedicated test account so unrelated balance activity cannot be mistaken for settlement. Save the transfer reference or transaction hash for later reconciliation.

## Builder Code

| Run | What to look for |
| --- | --- |
| `cargo run --locked --example approve_builder_fee -- <owner> <account> <builder-id> <max-fee>` | Preview in tenths of a basis point and in bp. With the master signer and `--submit`, check the cap in both markets. Use `0` to request clearance and check both results |
| `cargo run --locked --example order_with_builder -- <market> <symbol> <owner> <account> <price> <quantity> <builder-id> <fee> [buy\|sell]` | Spot sells and both Perps sides can charge a fee. Spot buys show attribution with zero Builder revenue. Compare the requested fee, approved fee ceiling and market cap. On submission, check the order attribution and read the actual fee from matching trades |
| `cargo run --locked --example builder_stats -- <builder-wallet>` | Mainnet summary and daily earnings, with the string `builderCode` shown as reported and empty summaries handled explicitly |

`<builder-id>` is the builder's numeric **trading account ID**, used in signed approvals and orders. Fees use tenths of a basis point. A value of `10` corresponds to 1 bp or 0.01%. The example requests a rate within the cap and reads the actual `builderFee` from the fill. The fee is already included in the total trade fee. To observe an existing order, pass its client ID to `account_events`. A still-open example order can be canceled by its printed client ID.

A live fee check requires an eligible Builder on the same network, a funded trader account, observed approval in the target market, and an order fill. See the [Builder Code guide](https://docs.sodex.com/for-developers/developers/builder-codes-in-trading).

## Streams

| Run | Features | What to look for |
| --- | --- | --- |
| `cargo run --locked --example subscribe -- <perps-symbol>` | `ws` | One typed L2 snapshot and a bounded shutdown |
| `cargo run --locked --example l4_book -- <market> <symbol>` | `ws` | A local price-level view, zero-quantity deletions and a fresh snapshot after a gap or exhaustion of the seeded depth |
| `cargo run --locked --example account_events -- <market> <owner> <account> <symbol> [<client-order-id-or-id:123>]` | `http,ws` | Reports each subscription acknowledgement, matching order updates and unique fills over 60 seconds. Reconciles recent fills after reconnect and exits with an error if either subscription was never acknowledged. |

## ValueChain and products

| Run | Features | What to look for |
| --- | --- | --- |
| `cargo run --locked --features evm --example balances -- <owner> <erc20-token>` | `evm` | Chain ID, native balance and ERC-20 balance formatted with token decimals |
| `cargo run --locked --features evm --example send_and_receipt -- <owner>` | `evm` | Simulation and gas estimate for a zero-value self-transfer. On submission, inspect the receipt, status and fee paid in wei |
| `cargo run --locked --features evm --example deposit_to_trading -- <market> <owner> <coin> <erc20-token> <raw-amount>` | `http,evm` | Use zero address for native SOSO (Trading balance symbol WSOSO) or the network ERC-20 address. Preview reads the configured activation fee. The mined Deposit event supplies the net credit. Only ERC-20 deposits require allowance. On submission, check receipts and then the destination trading balance |
| `cargo run --locked --example mirror_status -- <asset> <chain> [<deposit-or-withdraw-id-or-withdraw-tx> <reference>]` | `http` | Mainnet Mirror route and, when supplied, indexed status of a source-chain deposit or withdrawal |
| `cargo run --locked --features evm --example vault_preview -- <fund-id> <owner> <deposit-or-redeem> <raw-amount>` | `http,evm` | Mainnet Vault metadata, allowance, prepared call and actual simulation or revert. For CXMT, use the current fund ID and a sender whose allowance or share balance matches the operation |

For Mirror status, pass `deposit <source-tx-hash>`, `withdraw-id <withdrawal-id>`, or `withdraw-tx <tx-hash>` after the asset and chain.

To compile everything with the repository's pinned dependencies, run `cargo check --locked --examples --all-features`. To see the smallest manifest required by an example, use the feature column with `--no-default-features`. `sign_order`, `batch_prepare`, `error_handling` and `passive_quote` run offline.

## Additional runnable examples

Run each target with `cargo run --locked --example NAME -- ARGS`. Enable `--features evm` for targets marked EVM. `<target>` below expands to **four positional arguments** in this order: `<spot|perps> <symbol> <owner> <account-id>`. Write examples use testnet, start in preview, and accept the wallet flags above. Read-only and replay commands require no signer.

| Target | Arguments | Result |
| --- | --- | --- |
| `reconcile_builder_fees` | `[--mainnet] <target> <client-id\|id:order-id> [start-ms [end-ms]]` | Order attribution, individual fills, fee totals by currency and a check against cumulative executed quantity. A missing order or a quantity mismatch leaves coverage unknown. Queries inspect at most 100 history rows per endpoint per window. |
| `order_precision` | `<market> <symbol> <buy\|sell> <price-boundary> <quantity>` | Aligned price and size, deltas, tick, step and SDK validation after alignment. |
| `market_order` | `<target> <buy\|sell> quantity <base-qty>`, `… funds <quote-amount>`, or `… ioc <base-qty> <limit-price>` | Native market orders have no price ceiling. IOC limits bound execution price. The final order reports actual size, weighted execution price and remaining size or funds. |
| `error_handling` | none, offline | Four deterministic error paths, including a lost reply after the mock venue accepted the order. Follow with `order_lifecycle reconcile` for real observations. |
| `schedule_cancel` | `<target> <resting-buy-price> <quantity>` | Use a dedicated empty account. The exchange cancels all open orders for that account in the selected market. Submission verifies renewal, disarm, survival beyond the old deadline and cancellation after the final deadline. |
| `perps_bracket` | `<symbol> <owner> <account> <buy-entry-price> <quantity> <take-profit> <stop-loss>` | Long entry, mark-triggered limit TP and market SL, three client IDs, linked child order IDs and their statuses. Submission leaves the bracket on the exchange. |
| `twap_lifecycle` | `run <target> <side> <quantity> <minutes>` | Inspect a parent and its slices, cancel after a short observation, then check the active list and available history. |
| `dca_lifecycle` | `run <target> <side> <amount-per-run> <UTC-hour> <immediate:true\|false>` | Daily schedule with optional immediate first execution. Identify child fills by their parent-linked client ID. |
| `candles` | `<market> <symbol>` | Merge REST history with three live one-minute candle updates. On recovery, refresh the last provisional minute and fetch intervening closed bars. |
| `wealth_builder_preview` (EVM) | `<fund-id> [<owner> <builder-address> <rate> <cap-update> <raw-shares>]` | Mainnet product discovery. Escrow vaults use the full arguments to read the registry cap, encode/decode fee data and simulate redemption. A cap update of zero preserves the current cap. CLOB and bridged funds only need the fund ID. |
| `perps_risk` | `<symbol> <owner> <account>` | Market tiers and leverage limits alongside the user's margin configuration, available margin and positions. |
| `vault_portfolio` | `<owner>` | Mainnet positions, in-flight requests and realized/unrealized PnL, including empty portfolios. |
| `buy_and_transfer` (EVM) | `start <journal-path> <owner> <account> <spot-symbol> <base-token-on-ValueChain> <base-qty> <max-buy-price>`, then `resume <journal-path>` | IOC buy, reconcile fills, deduct fees charged in the base coin, cap by available balance, round down to supported precision and observe the destination balance. Before preparing a transfer, verify the supplied address against the base coin ID in the testnet ClobGateway. Use zero for native SOSO payouts. |
| `passive_quote` | none, offline | Bounded two-sided Post-only replay with a lost acknowledgment, a fill during a book gap, reconciliation, and cleanup of the session's own orders. |

Both strategy examples also accept `inspect <target> <parent-id>` (read only) and `cancel <target> <parent-id>` (preview or submit). Testnet availability of strategy history differs from mainnet. A slice row's order ID identifies the child; its client ID links to the parent. A zero observed during a partial history query is not proof that no trades occurred.

The buy-and-transfer journal is created exclusively on submission and locked during recovery. Keep it until destination settlement. Resume without wallet flags to inspect. Resume with `--submit` to proceed from a verified buy. A persisted transfer intent is only reconciled, including after a crash around dispatch. The journal records the submission outcome. A wallet balance change is only an observation. The ValueChain withdrawal event omits the Trading request ID, so the example leaves settlement unconfirmed and never repeats a journaled transfer.

## Extra modes on existing targets

| Target | Arguments | Purpose |
| --- | --- | --- |
| `approve_builder_fee` | `check [--mainnet] <owner> <builder-id>` | Read both independent approvals and their caps, without a wallet. |
| `order_lifecycle` | `reconcile [--mainnet] <target> <client-id\|id:order-id> [start-ms [end-ms]]` | Recover across process restarts from open orders, order history and fills. |
| `markets` | `coins` | Spot and Perps coin IDs and precision, collateral ratios, and a symbol ID / base coin ID example. |
| `batch_prepare` | none | Offline canonical bytes for Spot and Perps batch-level attribution, including mixed-Builder validation. |
| `api_key_lifecycle` | `register <owner> <account> <name> <key-address> <expiry-ms> standard` (or `builder <id> <cap>`) | Register and retain a temporary key for a separate process. The original invocation still revokes at the end. |
| `api_key_lifecycle` | `trade <target> <name> <post-only-buy-price> <quantity>` | In an API-key-only process, check registration, place an order and cancel it if resting. Use the agent's keystore or `SODEX_API_PRIVATE_KEY`. |
| `api_key_lifecycle` | `revoke <owner> <account> <name>` | With the owner signer, revoke on Spot and Perps and verify removal. |
| `mirror_status` | `<asset> <chain> bridge` or `<asset> <chain> custody <owner>` | Show method-specific minimum and the source of the destination address. An enabled custody address must already exist. |
| `mirror_status` | `<asset> <chain> watch-deposit <source-hash> [seconds]` | Wait for the first indexed record. Repeat with the same hash after timeout; the record contains the remote status. |
