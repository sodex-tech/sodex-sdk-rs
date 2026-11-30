# Attribute an order and reconcile Builder fees

A Trading approval names the Builder's **numeric trading account ID**. The trader's owner wallet grants the cap, and the trader's order requests a rate for that Builder. The statistics endpoint takes the Builder wallet address and returns a separate string field, `builderCode`.

1. Read the current cap in both markets. If the owner approves a maximum of `10`, the cap is 1 basis point (0.01%). Check that the target market observed the cap before sending an attributed order. See the [approval example](../../examples/builder/approve_builder_fee.rs).
2. Prepare an order for the same Builder. A requested rate of `5` is 0.5 bp and must fit both the approved cap and the market limit. Keep the client order ID. Spot and Perps both sign one Builder for the entire batch. See the [attributed order example](../../examples/builder/order_with_builder.rs).
3. Read the order attribution and then its fills. Spot buys can show attribution with zero Builder revenue. Spot sells and either Perps side can generate revenue. A resting order has no fill fee yet.
4. Sum actual `builderFee` amounts by fee currency, matching each fill once. The total trading fee already includes the Builder component. Check observed quantity against cumulative executed quantity; if they differ, narrow the history window or fetch missing fills before reporting a total. See [fee reconciliation](../../examples/builder/reconcile_builder_fees.rs).

**Wealth Builder fees** depend on fund type. An order-book fund uses Trading attribution. An escrow Vault uses the Builder's EVM address and packed fee data; the preview reads the registry cap and simulates redemption. A cap update of zero preserves the existing Vault cap. Bridged Vaults do not accept Builder fees. Actual escrow payment is determined at claim. See the [Wealth preview](../../examples/builder/wealth_builder_preview.rs) and [release limits](../releases/0.1.0.md).
