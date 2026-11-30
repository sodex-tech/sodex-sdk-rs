# Accounts and signing

Call `TradingClient::subaccounts(owner)` first. Select the returned primary account ID or an ID in its subaccount list. A risk query for an unrelated account can look like an empty account, so validate the selection before interpreting zero balances or positions. See the [account example](../../examples/trading/account.rs).

| Identifier | Where it belongs |
| --- | --- |
| Owner wallet address | Wallet-scoped queries and owner authorizations |
| Numeric trading account ID | The account whose balance, order or position the action changes |
| API key name and signer address | Identify a registered delegated signer for Trading writes |
| Builder account ID | Identifies the fee recipient in Trading approvals and attributed orders |
| EVM chain ID | Identifies the network used for transaction signing |

The master wallet registers the delegated key with a name, public address and expiry in milliseconds. Check registration in the Spot and Perps account views before handing the key to a trading process. Use the delegated signer and registered key name for its orders. Registration can also grant an account-level Builder approval. To remove that approval, clear its cap separately. The [API key lifecycle example](../../examples/trading/api_key_lifecycle.rs) includes registration, delegated trading and revocation.

Trading coordinates millisecond nonces per signing address within the process. If several processes share that address, reserve unique millisecond nonces centrally and pass them to both `submit_with_nonce` and `authorize_with_nonce`. Independent signing addresses can use the default allocator. ValueChain transactions instead use the sender's on-chain transaction count.

For local use the write examples accept `--submit --keystore <name>` and read the Foundry keystore under `~/.foundry/keystores/`. To check signing and recovery offline, run the [signing example](../../examples/trading/sign_order.rs) with an ephemeral signer.
