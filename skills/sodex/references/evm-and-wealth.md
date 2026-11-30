# ValueChain and Wealth

For a Wealth request, query the fund and read its current type and contract addresses. Use the Spot symbol for a CLOB fund. Use its current Vault and asset addresses for an escrow vault. A bridged fund follows its external route. Select the route before preparing an operation.

Use `wealth vault <fund-id> info` to discover the Vault and read its minimum deposit and redemption amounts. The amounts are raw integers. Use asset and share decimals when presenting whole units. For a direct deposit, check the token allowance to the discovered Vault. Inspect in-flight records and eligible claims after the transaction succeeds.

When previewing a direct or relayed action, report network, fund, contract, owner, recipient where applicable, action and raw units. A relayed deposit can use a token permit or existing allowance. The token permit and Vault request have independent domains and nonce sources. Use a configured integration ID only when the user asks for relayed execution.

After relay submission, retain the returned transaction hash and use `relayer status`, following a replacement hash if returned. Use the EVM receipt for chain execution and Wealth history or in-flight records for product settlement. A local attempt fingerprint is not a remote transaction hash.

For general EVM operations, `evm broadcast --dry-run` decodes a signed transaction locally. Review the chain ID, target, sender and value before broadcasting. Use the precomputed transaction hash to reconcile an uncertain response.
