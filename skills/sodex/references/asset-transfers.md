# Asset transfers

Use `transfer trading` for Spot → Perps, Spot → the account owner's ValueChain wallet, and Perps → Spot. Resolve the source coin ID and decimals before preparing the amount. Keep the original transfer ID and compare both source and destination balances against their previous states. Inspect account events for the operation where available. After a timeout, preserve the ID and reconcile before repeating a transfer.

For assets already held on ValueChain, use `transfer evm-deposit` to prepare a ClobGateway call. Amounts are in raw token units. ERC-20 deposits require an allowance to ClobGateway. Use `--max-fee-per-gas` and `--max-priority-fee-per-gas` to cap fees in wei per gas. Use `--max-total-fee` to cap the gas cost in wei, excluding the deposit amount. Native deposits include the amount as transaction value. After the EVM receipt succeeds, check the destination trading balance for credit.

For external deposits and withdrawals, use `mirror` on mainnet. Fetch asset configuration to match the exact token, chain, and route. A custody address must be enabled and verified against its ValueChain record before being used as a destination. If address creation is pending, poll the read endpoint.

Preview a withdrawal with its exact receiver, memo, base-unit amount and deadline. Pass `--expected-digest` to require a match with the permit digest computed using the on-chain nonce before signing. A dry run echoes the supplied digest with `digest_verified: false`. Keep the ValueChain transaction hash after submission, and query Mirror status with the external chain and withdrawal ID or transaction hash. A successful broadcast or receipt precedes external settlement. For external deposits, use the chain and original external transaction hash.
