# From market discovery to a valid order

Fetch `spot_symbols(None)` or `perps_symbols(None)` from the client that will submit the order. Select the exact trading symbol, then pass its typed model to `OrderRequest::prepare_spot` or `prepare_perps`. Keeping the market record ties validation to the venue's current tick size, quantity step and order bounds.

Use decimal arithmetic for price, size and notional. Quantize a proposed size to the step, then recheck its notional at the chosen price. A zero maximum price, quantity or notional disables that upper bound. For Perps, inspect leverage, margin tiers and your account configuration before sizing the position. The [precision example](../../examples/trading/order_precision.rs) shows how rounding affects a price boundary and the final validated quantity.

`order_book` returns depth on both sides. An empty side has no best price. For a continuously maintained book, start from a stream snapshot, apply updates in order and remove a price level when its updated size is zero. When the last known price on a side of a depth-limited snapshot disappears, request a new snapshot before reporting that side’s best price. After a gap or reconnection, discard the local levels and wait for a fresh snapshot. See the [L4 book example](../../examples/streams/l4_book.rs).

For candles, the current interval can change. Retain its opening timestamp and replace that bar as updates arrive. After reconnecting, refresh the provisional interval and fetch intervening closed bars via REST. See the [candle example](../../examples/streams/candles.rs).
