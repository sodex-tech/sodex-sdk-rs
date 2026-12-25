# Query products and preview settlement

Use the mainnet gateway for product queries. Start with the ID and authorization required by the service. A fund position, an on-chain share balance and an in-flight redemption describe different stages of the same holding.

| Task | Client and first read | Follow-up |
| --- | --- | --- |
| Find a fund, quote, or inspect a portfolio | `WealthClient::fund_summaries`, `rfq_quote_typed` (including SSI-v2 quotes), or `positions` | Use the fund ID with `fund_detail`; query `in_flight` for outstanding requests and `pnl` for the owner's portfolio. |
| Inspect a deposit route or refund | `MirrorClient::asset_configs` | Select the external chain and enabled method. Use `chain_deposit_address` for a custody address, then `deposit_transfer_status` with the source hash. For an AML-rejected deposit, sign `DepositRefund::from_rejected_order` and submit with `submit_deposit_refund`. |
| Read rewards | `RewardsClient::points_week` for the public schedule | For a private account query, use `sign_in_with_review` with the owner's signer. Inspect the exact challenge in the callback and return an error if it requests anything beyond the intended login. Pass the returned token to `points_summary`. Treat that token as a credential. |
| Check a sponsored transaction | `RelayerClient::transaction_status` with the hash | Follow its reported state, then inspect the ValueChain receipt where applicable. |

The SDK convenience method `RewardsClient::sign_in` skips semantic challenge inspection. The CLI asks for confirmation on the controlling terminal. Use `sodex rewards login --accept-challenge` to explicitly skip that review.

For an escrow Vault preview, fetch the fund detail, resolve the Vault and asset, then inspect minima, allowance or shares for the intended sender. Supply the deposit amount in asset base units or the redemption amount in raw shares. A successful simulation describes execution against the observed state. Actual share issuance, redemption settlement and claim each need their own observation. See the [Vault preview](../../examples/products/vault_preview.rs), [portfolio example](../../examples/products/vault_portfolio.rs) and [0.1.0 mainnet scope](../releases/0.1.0.md).
