# Errors and recovery

Branch on `error.kind` and use the optional `Error.http_status` field for the HTTP response status. The human-readable message can change. For a write, record the network, account and operation reference before taking recovery action. The SDK marks `Error`, `ErrorKind` and the WebSocket enums `Channel`, `Event`, `TypedEvent` and `StreamData` as `#[non_exhaustive]`. Use `..` when destructuring the error and a fallback arm when matching the enums.

| Observation | Next action |
| --- | --- |
| `InvalidInput`, `MissingConfiguration` or `SigningFailed` during preparation or signing | Correct the inputs, configuration or signer. Recheck network, trading account and current symbol rules. |
| `NetworkMismatch` or `UnsupportedNetwork` | Check the RPC chain ID or select a network supported by the product. |
| HTTP 429 | Read the gateway detail and optional `retry_after_seconds`. Respect the delay before retrying a read. For writes, establish the outcome of the original request first. |
| `BusinessRejected` | Inspect the gateway reason. For API key registration and Builder approvals, read back both Spot and Perps state before changing the cap or key again. |
| `RpcRejected` during EVM simulation | Inspect `rpc_code`, message and optional `revert_data`. Check sender, balance, allowance and call arguments. |
| `ConnectionFailed` or `DecodeFailed` on a read | Retry a transient connection failure. For a decoding error, capture the endpoint and redacted response and check the expected schema. |
| `SubmissionUnknown` | Look up the original client order ID, transfer reference or transaction hash in `error.reference` when available. Retain the uncertain state until the venue or chain supplies evidence. |
| A batch returns `partial`, `rejected` or `unknown` | Inspect ordered item references. Reconcile unresolved items individually before issuing further orders or cancellations. |
| Broadcast hash with no receipt yet | Poll by hash. After inclusion, inspect status and actual gas used. A successful deposit also requires destination credit. |

For API key registration and Builder approvals, HTTP 429 or a gateway failure consistent with partial execution yields `SubmissionUnknown`. Check both Spot and Perps authorizations before retrying.

A stop-order modification also yields `SubmissionUnknown` if the gateway echoes a conflicting target order ID or client order ID. Reconcile the original target using open orders, history and fills over the submission window. A missing row on the latest page is inconclusive. See the [order guide](../guides/order-lifecycle.md) and [offline error example](../../examples/trading/error_handling.rs).

Mirror withdrawal signing reads the permit nonce and computes the EIP-712 digest locally for `SoDexTokenCallForPermit` version `1.0.0` on mainnet (chain ID `286623`). A zero or mismatched `hashCallForPermit` result returns `SigningFailed` before the caller's verifier or signer runs. Check the RPC endpoint and the deployed permit contract's domain and withdrawal type before retrying.

Use `WithdrawalCommand::permit_digest(nonce, deadline)` to reproduce the digest offline. To apply an additional check before signing, use `sign_with_verifier` or pass `--expected-digest` to `sodex mirror withdraw`.
