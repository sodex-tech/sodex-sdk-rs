# Simulate, broadcast and confirm a ValueChain transaction

Use `EvmClient` with the `evm` feature. Verify the RPC chain ID, then read the native balance through its provider or an ERC-20 balance through `token_balance(token, owner)`. ERC-20 amounts are integers in the token's base units. Query its decimals before formatting a balance. See the [balances example](../../examples/evm/balances.rs).

1. Build a `ContractCall` with the intended sender, target, calldata and native value. Simulate the same call with `call`, then use `estimate_gas` against current state. For a revert, preserve the RPC code and revert data when available.
2. Submit via `send_call` using the sender's wallet. The default fee path consults the RPC priority-fee suggestion. To enforce a budget before signing, pass `FeeCaps` to `send_call_with_caps`. The equivalent `sodex transfer evm-deposit` flags are `--max-fee-per-gas` and `--max-priority-fee-per-gas` in wei per gas, and `--max-total-fee` in wei for gas alone.
3. Save the transaction hash and fetch its receipt. A pending hash can be queried again. Once mined, inspect the receipt status and compute the actual gas fee in wei as `gas_used × effective_gas_price`. A mined transaction can revert and consume gas.
4. If the RPC reply is lost, use the hash in the error reference. If the send future was cancelled during dispatch, recover the nonce and hash from `pending_transactions(sender)` on the same client or a clone. Check the transaction and receipt by hash before issuing another write. For a deposit, also check the destination Trading balance. Use `acknowledge_transaction(sender, hash)` after reconciliation.

Clones of one client share nonce coordination across `send_call` and raw `broadcast` for each sender. Independently constructed clients and separate processes maintain their own nonce state. For recovery across a restart, use `prepare_signed_call` and persist its signed bytes and preview before calling `broadcast`. The preview contains the nonce and hash for readback even if dispatch is interrupted.

The [send and receipt example](../../examples/evm/send_and_receipt.rs) simulates a zero-value testnet self-transfer by default. Passing its submission flag broadcasts it and incurs a gas fee.
