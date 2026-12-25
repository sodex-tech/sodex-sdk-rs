# Trading

A wallet address identifies the owner of a Trading account. An account ID selects a main account or subaccount. A named API key selects the signing identity. Obtain the account ID from account state or the public subaccounts query. Use an encrypted local keystore for signing. `sodex check trading` verifies the selected account and can compare the local signer with the account owner or registered key.

`sodex wallet list` shows the shared Foundry keystores in `~/.foundry/keystores/`. Use `--keystore NAME` with a Foundry wallet, or pass the user's explicit path. For a new wallet, use `sodex wallet create --name NAME` and let the user enter the password at the terminal prompt. Use `sodex wallet address NAME` or `cast wallet address --account NAME` to confirm the address.

When the user asks what an order or cancellation would do, use `order place --dry-run` or `order cancel --dry-run` and stop after reporting the result. Show network, account, market, side, order type, quantity and units, price conditions, and the estimate basis when present. Previews are unsigned and may read market or order data. A market quantity order can have a variable execution price; IOC market orders accept `--price` for protection, and Spot single-order commands accept `--direct`.

When the user requests an actual submission, use the specified network, account and intent. Record the client order ID before submitting. Distinguish `submitted` from the order status returned by `order get` or the account order stream. Market filters, balances and conditions can change between preview and submission.

If an order write reports `submission_unknown`, use the original order or client order ID to check open orders, recent history and account events. Keep the result unknown if the available history and events cannot establish the outcome. Avoid repeating the write on the basis of a single empty query.

API key registration and Builder fee approval apply to Spot and Perps (pass `--market` to `api-key register` for a single market). After an uncertain result, use `sodex api-key registered <OWNER> --account-id <ID> --name <NAME>` or `sodex public <OWNER> builders` on the selected network. Check each market before retrying. API key revocation uses the master wallet and accepts `spot`, `perps`, or `both` (`api-key revoke both` submits each market independently).

For multiple orders, prefer the market's `advanced batch-place` or `advanced batch-cancel` and preview the JSON request first. On a partial result, use item references and statuses. Query orders and fills after reconnecting. Preserve unknown items until evidence resolves them. After a replacement, use the order ID and client order ID returned by the gateway, then confirm the amended price and quantity in the open order or an account event. The original numeric order ID can be retained.

Use `advanced action` for replacement, scheduled cancellation, leverage, margin, credit, TP/SL modification (`modify-stop`, `modify-stops`), TWAP or DCA (including `modify-dcas`). Use the appropriate account query for open strategies, history and fills. The account owner and signer may differ.

Use `perps advanced place-stop` for a standalone stop or a reduce-only position exit, and `perps advanced place-bracket` for a new entry with attached exits. Read the command help and preview the JSON request first. Confirm the trigger price, the execution type, and each leg's client order ID. The trigger uses the mark price. Reconcile each leg after submission or cancellation.
