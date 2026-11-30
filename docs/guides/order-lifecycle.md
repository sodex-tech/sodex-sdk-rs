# Place an order and determine its outcome

1. Fetch the typed symbol, choose the trading account and generate a distinct client order ID. Persist the network, market, symbol, owner, account ID, client order ID and submission time before sending. These identify the order even if the process loses the reply.
2. Prepare the request with that symbol's rules. Inspect its preview for side, quantity, limit price and time in force. A post-only limit is intended to rest on the book. An IOC limit can fill partially and cancel its remainder.
3. Submit the prepared action once. Record the returned reference and exchange order ID when available. Acceptance establishes that the request reached the venue. Use order updates or REST to learn whether it rested, filled or was canceled.
4. Match fills by order ID and deduplicate by trade ID. A canceled order can have fills from before cancellation. Compare observed fill quantity with the order's executed quantity before computing a final average price or fee.

If the reply is lost, look up the original client ID using open orders, order history and trades for the submission window. Preserve both client references after a replacement and follow the returned order identifiers. For batches, inspect each item's reference and status; an accepted sibling can still be live after another item fails. The [order lifecycle example](../../examples/trading/order_lifecycle.rs) includes recovery after a restart. The [batch example](../../examples/trading/batch_orders.rs) reconciles outcomes before cancellation.

To practice a lost reply without credentials or a network connection, run:

```sh
cargo run --locked --no-default-features --example error_handling
```
