# Follow account orders and fills

Subscribe to `Channel::AccountOrderUpdate` and `Channel::AccountTrade` with the same market, owner, account ID and symbol filter. Consume each subscription with `EventStream::next_typed()`. An acknowledged subscription can remain idle for its entire observation window.

| Event | What the consumer should do |
| --- | --- |
| `Connected` | Mark this channel as acknowledged. Track each subscription independently. |
| `Data` | Correlate updates by order ID or client order ID. Deduplicate fills by trade ID within the account and market. |
| `Disconnected` or `Gap` | Mark the affected local view as incomplete and retain its last known identifiers. |
| `Recovered` | The SDK has reconnected and obtained a fresh subscription acknowledgement. Read open orders, order history and trades across the missing interval. |
| `Error` or end of stream | Surface the error or termination and reconcile outstanding orders. |

The SDK handles heartbeats and resubscription. Applications that need complete history must retain a checkpoint and reconcile by REST. Allow overlap when fetching fills around a disconnect and deduplicate those seen over both transports. Busy accounts may require narrower history windows than the latest page covers.

The [account events example](../../examples/streams/account_events.rs) watches both channels for 60 seconds and prints acknowledgement and match counts. It can reconcile a particular order on recovery. For restart recovery using persisted order references, see the [order lifecycle](order-lifecycle.md).
