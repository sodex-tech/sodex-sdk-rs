# Trace funds from source to destination

Choose the route first. A Trading coin ID, an ERC-20 address and an external-chain asset can identify different representations of the same asset. Use the selected network's asset metadata and preserve the identifier for each leg.

| Route | Amount and identifier | Completion check |
| --- | --- | --- |
| Spot ↔ Perps | Trading decimal amount, transferable coin and account ID | Save the transfer ID and compare destination Trading balances. |
| Same-market transfer (`Internal` / `Subaccount`) | `TransferRoute::Internal` or `TransferRoute::Subaccount` with destination account ID | Save the transfer ID and compare both account balances. |
| Spot → ValueChain | Trading decimal amount and base coin ID | Resolve the withdrawal token with `EvmClient::withdrawal_token`. Zero denotes a native SOSO payout. Check the owner's native or ERC-20 balance accordingly. |
| Perps → ValueChain | Two transfers via Spot | Confirm the Perps → Spot credit before preparing the Spot → ValueChain leg. Keep both references. |
| ValueChain → Trading | Native value or ERC-20 raw units and target market | Check the registered asset and current activation fee before approval. Use the matching `Deposit` event’s net amount to check the destination Trading balance. |
| External chain ↔ Mirror | Asset, chain and enabled bridge or custody route | Save the source-chain deposit hash or withdrawal ID/hash. Read the indexed status and check the destination credit. For an AML-rejected deposit, build a `DepositRefund::from_rejected_order`, sign offline with `DepositRefund::sign`, and submit via `MirrorClient::submit_deposit_refund`. |

Capture the destination balance before dispatch. On an active account, a balance increase alone cannot identify which transfer produced it. Correlate the amount, reference and status; use a dedicated account when reproducing the examples. A source transaction receipt can arrive before the destination credits funds.

The [buy and transfer example](../../examples/trading/buy_and_transfer.rs) deducts base-asset fill fees and rounds the transferable quantity down. It journals the intent and submission outcome. Recovery reports an observed balance target separately from confirmed settlement because the ValueChain withdrawal event omits the Trading request ID. For funding Trading from an EVM wallet, use the [deposit example](../../examples/evm/deposit_to_trading.rs). For external routes, use the [Mirror status example](../../examples/products/mirror_status.rs).
