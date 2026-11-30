# Errors and recovery

Branch on Rust's non-exhaustive `ErrorKind` and retain the original request context. The human-readable message can change. For a write, record the network, account and operation reference before taking recovery action.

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

For a missing order, query open orders, history and fills over the original submission window. A missing row on the latest page is inconclusive. For API key registration and Builder approvals, a request may have affected only one market. The [offline error example](../../examples/trading/error_handling.rs) reproduces a lost order reply; the [order guide](../guides/order-lifecycle.md) covers readback.
