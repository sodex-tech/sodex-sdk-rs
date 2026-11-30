# Markets and streams

Select Spot or Perps from the request. Use `markets` to resolve the exact exchange symbol when needed. Public market reads require no wallet. Use a single `book`, `trades`, `candles` or `data` query for a snapshot or history. Use `book --limit <depth>` to request depth. In JSON, read `data.book.bids` and `data.book.asks` for the levels or `data.best_bid` and `data.best_ask` for the top price and size. A null best level indicates an empty side.

For continuous updates, use the matching market's `stream` command. Use the requested time or count as the stopping condition. The count applies to data events. Account streams use an EVM address and may use a trading account ID where the channel supports it.

When a book stream reports a gap or disconnection, discard the prior locally maintained book. After recovery, wait for a new snapshot before processing deltas. Report the last observed time when data is unavailable or stale.
