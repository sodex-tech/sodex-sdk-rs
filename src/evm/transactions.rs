use super::{EvmClient, SenderNonce};

use crate::{Address, B256, Error, ErrorKind, Market, Network, Result, U256};

use alloy::{
    consensus::{Transaction, TxEnvelope, transaction::SignerRecoverable},
    eips::eip2718::{Decodable2718, Encodable2718},
    network::{Ethereum, EthereumWallet, NetworkWallet},
    primitives::Bytes,
    providers::Provider,
    rpc::types::{TransactionInput, TransactionRequest},
    sol,
    sol_types::SolCall,
};
use serde::Serialize;

sol! {
    #[sol(rpc)]
    interface IClobGateway {
        function getAsset(uint256 index) external view returns (address);
        event Deposit(uint256 indexed userId, address indexed asset, uint256 destination, uint256 amount);
        error ErrorUserNotFound();
        function getUserId(address user) external view returns (uint256);
        function isAccountActivationFeeEnabled() external view returns (bool);
        function isActivationFreeAccount(address sender) external view returns (bool);
        function getAccountActivationFee(address token) external view returns (uint256);
        function WSOSO() external view returns (address);
        function depositERC20(address token, uint256 amount) external payable;
        function depositERC20(address token, uint256 amount, address recipient, uint256 destination) external payable;
    }
}

impl EvmClient {
    /// Check the Trading coin against the asset deposited into ClobGateway.
    /// Native SOSO and its wrapped ERC-20 both deposit as WSOSO.
    pub async fn deposit_asset(&self, coin_id: u64, token: Address) -> Result<Address> {
        let gateway = IClobGateway::new(CLOB_GATEWAY, self.provider());
        let asset = gateway.getAsset(U256::from(coin_id)).call().await?;
        let supplied = if token.is_zero() {
            gateway.WSOSO().call().await?
        } else {
            token
        };
        if asset.is_zero() || asset != supplied {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                format!("deposit token {token} does not match Trading coin {coin_id} ({asset})"),
            ));
        }
        Ok(asset)
    }

    /// Quote the current activation fee in raw units for a self-deposit of the registered asset.
    pub async fn deposit_activation_fee(&self, owner: Address, asset: Address) -> Result<U256> {
        let gateway = IClobGateway::new(CLOB_GATEWAY, self.provider());
        if !gateway.isAccountActivationFeeEnabled().call().await?
            || gateway.isActivationFreeAccount(owner).call().await?
        {
            return Ok(U256::ZERO);
        }
        match gateway.getUserId(owner).call().await {
            Ok(_) => return Ok(U256::ZERO),
            Err(e)
                if e.as_decoded_error::<IClobGateway::ErrorUserNotFound>()
                    .is_some() => {}
            Err(e) => return Err(e.into()),
        }
        let fee = gateway.getAccountActivationFee(asset).call().await?;
        if fee.is_zero() {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "this asset cannot activate a new Trading account",
            ));
        }
        Ok(fee)
    }

    /// ValueChain token credited by a Trading withdrawal. Zero denotes native SOSO.
    pub async fn withdrawal_token(&self, coin_id: u64) -> Result<Address> {
        let gateway = IClobGateway::new(CLOB_GATEWAY, self.provider());
        let asset = gateway.getAsset(U256::from(coin_id)).call().await?;
        if asset.is_zero() {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                format!("unregistered Trading coin ID {coin_id}"),
            ));
        }
        Ok(if asset == gateway.WSOSO().call().await? {
            Address::ZERO
        } else {
            asset
        })
    }
}

pub const CLOB_GATEWAY: Address = Address::repeat_byte(1);

#[derive(Debug, Clone, Serialize)]
pub struct ContractCall {
    pub from: Option<Address>,
    pub to: Address,
    pub data: Bytes,
    pub value: U256,
}

impl ContractCall {
    fn request(&self) -> TransactionRequest {
        TransactionRequest {
            from: self.from,
            to: Some(self.to.into()),
            value: Some(self.value),
            input: TransactionInput::new(self.data.clone()),
            ..Default::default()
        }
    }
}

pub fn trading_deposit(
    from: Address,
    token: Address,
    amount: U256,
    destination: Market,
) -> Result<ContractCall> {
    if from.is_zero() || amount.is_zero() {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "deposit needs a sender and positive amount",
        ));
    }
    let data = match destination {
        Market::Spot => IClobGateway::depositERC20_0Call { token, amount }.abi_encode(),
        Market::Perps => IClobGateway::depositERC20_1Call {
            token,
            amount,
            recipient: from,
            destination: U256::from(1),
        }
        .abi_encode(),
    };
    Ok(ContractCall {
        from: Some(from),
        to: CLOB_GATEWAY,
        data: data.into(),
        value: if token.is_zero() { amount } else { U256::ZERO },
    })
}

/// Optional EIP-1559 spending limits in wei (per gas or per transaction).
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct FeeCaps {
    pub max_fee_per_gas: Option<u128>,
    pub max_priority_fee_per_gas: Option<u128>,
    pub max_total_fee: Option<u128>,
}

impl FeeCaps {
    pub fn with_max_fee_per_gas(mut self, cap: u128) -> Self {
        self.max_fee_per_gas = Some(cap);
        self
    }

    pub fn with_max_priority_fee_per_gas(mut self, cap: u128) -> Self {
        self.max_priority_fee_per_gas = Some(cap);
        self
    }

    pub fn with_max_total_fee(mut self, cap: u128) -> Self {
        self.max_total_fee = Some(cap);
        self
    }

    fn check(self, fees: FeeEstimate) -> Result<()> {
        for (name, estimate, cap) in [
            (
                "max fee per gas",
                fees.max_fee_per_gas,
                self.max_fee_per_gas,
            ),
            (
                "max priority fee per gas",
                fees.max_priority_fee_per_gas,
                self.max_priority_fee_per_gas,
            ),
            ("max total fee", fees.max_total_fee, self.max_total_fee),
        ] {
            if let Some(cap) = cap
                && estimate > cap
            {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    format!("{name} estimate {estimate} exceeds cap {cap} (wei)"),
                ));
            }
        }
        Ok(())
    }
}

/// Upper bound on gas costs in wei, excluding the value sent by the call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct FeeEstimate {
    pub gas_limit: u64,
    pub max_fee_per_gas: u128,
    pub max_priority_fee_per_gas: u128,
    pub max_total_fee: u128,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PendingTransaction {
    pub sender: Address,
    pub nonce: u64,
    pub hash: B256,
}

#[derive(Debug, Clone)]
pub struct SignedTransaction {
    pub bytes: Bytes,
    pub preview: SignedTransactionPreview,
}

#[derive(Debug, Clone, Serialize)]
pub struct SignedTransactionPreview {
    pub hash: B256,
    pub chain_id: u64,
    pub from: Address,
    pub to: Option<Address>,
    pub nonce: u64,
    pub value: U256,
    pub gas_limit: u64,
    pub data: Bytes,
}

pub fn inspect_signed_transaction(
    network: Network,
    bytes: &[u8],
) -> Result<SignedTransactionPreview> {
    let mut input = bytes;
    let envelope = TxEnvelope::decode_2718(&mut input)
        .map_err(|_| Error::new(ErrorKind::InvalidInput, "malformed EIP-2718 transaction"))?;
    if !input.is_empty() {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "trailing signed transaction bytes",
        ));
    }
    let chain_id = network.chain_id();
    if envelope.chain_id() != Some(chain_id) {
        return Err(Error::new(
            ErrorKind::NetworkMismatch,
            format!("signed transaction must specify chain ID {chain_id}"),
        ));
    }
    let from = envelope
        .recover_signer()
        .map_err(|_| Error::new(ErrorKind::InvalidInput, "invalid transaction signature"))?;
    Ok(SignedTransactionPreview {
        hash: *envelope.tx_hash(),
        chain_id,
        from,
        to: envelope.to(),
        nonce: envelope.nonce(),
        value: envelope.value(),
        gas_limit: envelope.gas_limit(),
        data: envelope.input().clone(),
    })
}

impl EvmClient {
    pub async fn call(&self, call: &ContractCall) -> Result<Bytes> {
        self.provider()
            .call(call.request())
            .await
            .map_err(Error::from)
    }

    pub async fn estimate_gas(&self, call: &ContractCall) -> Result<u64> {
        self.provider()
            .estimate_gas(call.request())
            .await
            .map_err(Error::from)
    }

    /// Estimate the EIP-1559 fees and simulate gas usage with the given sender.
    pub async fn estimate_call_fees(
        &self,
        from: Address,
        call: &ContractCall,
    ) -> Result<FeeEstimate> {
        if call.from.is_some_and(|sender| sender != from) {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "call sender differs from the requested sender",
            ));
        }
        self.check_chain_id().await?;
        let latest = alloy::eips::BlockNumberOrTag::Latest;
        let history = match self.provider().get_fee_history(10, latest, &[20.0]).await {
            Ok(history) => history,
            Err(super::TransportError::NullResp | super::TransportError::UnsupportedFeature(_)) => {
                Default::default()
            }
            Err(err)
                if err
                    .as_error_resp()
                    .is_some_and(|e| matches!(e.code, -32601 | -32004)) =>
            {
                Default::default()
            }
            Err(err) => return Err(err.into()),
        };
        let base_fee = match history.latest_block_base_fee().filter(|fee| *fee > 0) {
            Some(fee) => fee,
            None => self
                .provider()
                .get_block_by_number(latest)
                .await?
                .and_then(|block| block.header.base_fee_per_gas)
                .map(u128::from)
                .ok_or_else(|| {
                    Error::new(ErrorKind::DecodeFailed, "missing latest block base fee")
                })?,
        };
        let mut rewards: Vec<_> = history
            .reward
            .unwrap_or_default()
            .into_iter()
            .filter_map(|row| row.first().copied())
            .filter(|reward| *reward > 0)
            .collect();
        rewards.sort_unstable();
        let median = if rewards.is_empty() {
            1
        } else {
            rewards[(rewards.len() - 1) / 2].midpoint(rewards[rewards.len() / 2])
        };
        let max_priority_fee_per_gas = self
            .provider()
            .get_max_priority_fee_per_gas()
            .await?
            .max(median);
        let max_fee_per_gas = base_fee
            .checked_mul(2)
            .and_then(|base| base.checked_add(max_priority_fee_per_gas))
            .ok_or_else(|| {
                Error::new(
                    ErrorKind::InvalidInput,
                    "ValueChain fee estimate exceeds supported range",
                )
            })?;
        if max_priority_fee_per_gas > max_fee_per_gas {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "priority fee exceeds maximum fee",
            ));
        }
        let mut request = call.request();
        request.max_fee_per_gas = Some(max_fee_per_gas);
        request.max_priority_fee_per_gas = Some(max_priority_fee_per_gas);
        request.from = Some(from);
        let gas_limit = self.provider().estimate_gas(request).await?;
        let max_total_fee = max_fee_per_gas
            .checked_mul(u128::from(gas_limit))
            .ok_or_else(|| {
                Error::new(
                    ErrorKind::InvalidInput,
                    "ValueChain total fee exceeds supported range",
                )
            })?;
        Ok(FeeEstimate {
            gas_limit,
            max_total_fee,
            max_fee_per_gas,
            max_priority_fee_per_gas,
        })
    }

    /// Sign and broadcast using the wallet's default sender when the call omits it.
    /// Clones of this client coordinate nonces. Reconcile outstanding transactions
    /// before switching client instances.
    pub async fn send_call(&self, call: &ContractCall, wallet: EthereumWallet) -> Result<B256> {
        let from = call
            .from
            .unwrap_or_else(|| NetworkWallet::<Ethereum>::default_signer_address(&wallet));
        self.send_call_with_caps(wallet, from, call, FeeCaps::default())
            .await
    }

    /// Enforce fee caps before nonce allocation and signing, then broadcast once.
    pub async fn send_call_with_caps(
        &self,
        wallet: EthereumWallet,
        from: Address,
        call: &ContractCall,
        caps: FeeCaps,
    ) -> Result<B256> {
        let request = self.call_request(&wallet, from, call, caps).await?;
        let mut state = self.sender_nonce(from).await;
        let signed = self.sign_request(&mut state, wallet, from, request).await?;
        self.dispatch(&mut state, &signed.bytes, &signed.preview)
            .await
    }

    /// Reserve a nonce and sign without broadcasting. Persist the bytes and preview
    /// before calling [`Self::broadcast`]. Broadcast or explicitly acknowledge a
    /// discarded reservation to release it. Later nonces may wait for this one.
    pub async fn prepare_signed_call(
        &self,
        wallet: EthereumWallet,
        from: Address,
        call: &ContractCall,
        caps: FeeCaps,
    ) -> Result<SignedTransaction> {
        let request = self.call_request(&wallet, from, call, caps).await?;
        let mut state = self.sender_nonce(from).await;
        let signed = self.sign_request(&mut state, wallet, from, request).await?;
        state.reclaimable_gaps.remove(&signed.preview.nonce);
        state
            .reserved
            .insert(signed.preview.nonce, signed.preview.hash);
        Ok(signed)
    }

    async fn call_request(
        &self,
        wallet: &EthereumWallet,
        from: Address,
        call: &ContractCall,
        caps: FeeCaps,
    ) -> Result<TransactionRequest> {
        if wallet.signer_by_address(from).is_none() {
            return Err(Error::new(
                ErrorKind::SigningFailed,
                "wallet has no signer for the transaction sender",
            ));
        }
        let fees = self.estimate_call_fees(from, call).await?;
        caps.check(fees)?;
        let mut request = call.request();
        request.from = Some(from);
        request.chain_id = Some(self.config.network().chain_id());
        request.gas = Some(fees.gas_limit);
        request.max_fee_per_gas = Some(fees.max_fee_per_gas);
        request.max_priority_fee_per_gas = Some(fees.max_priority_fee_per_gas);
        Ok(request)
    }

    async fn sign_request(
        &self,
        state: &mut SenderNonce,
        wallet: EthereumWallet,
        from: Address,
        mut request: TransactionRequest,
    ) -> Result<SignedTransaction> {
        if !state.cached {
            let pending = self
                .provider()
                .get_transaction_count(from)
                .pending()
                .await?;
            state.observe_pending(pending);
        }
        state.reclaimable_gaps.retain(|nonce| {
            *nonce >= state.rpc_pending
                && !state.reserved.contains_key(nonce)
                && !state.pending.values().any(|tx| tx.nonce == *nonce)
        });
        let mut nonce = state
            .reclaimable_gaps
            .first()
            .copied()
            .unwrap_or(state.next);
        while state.occupied(nonce) {
            nonce = nonce.checked_add(1).ok_or_else(nonce_exhausted)?;
        }
        if nonce == u64::MAX {
            return Err(nonce_exhausted());
        }
        request.nonce = Some(nonce);
        let transaction = NetworkWallet::<Ethereum>::sign_request(&wallet, request)
            .await
            .map_err(|error| Error::new(ErrorKind::SigningFailed, error.to_string()))?;
        let bytes = Bytes::from(transaction.encoded_2718());
        let preview = inspect_signed_transaction(self.config.network(), &bytes)?;
        if preview.from != from || preview.nonce != nonce {
            return Err(Error::new(
                ErrorKind::SigningFailed,
                "unexpected ValueChain signer or nonce",
            ));
        }
        Ok(SignedTransaction { bytes, preview })
    }

    /// Validate the chain and broadcast under the same sender lock as [`Self::send_call`].
    /// Explicit same-nonce replacements and higher nonces are allowed.
    pub async fn broadcast(&self, bytes: &[u8]) -> Result<B256> {
        let preview = inspect_signed_transaction(self.config.network(), bytes)?;
        self.check_chain_id().await?;
        let mut state = self.sender_nonce(preview.from).await;
        self.dispatch(&mut state, bytes, &preview).await
    }

    async fn dispatch(
        &self,
        state: &mut SenderNonce,
        bytes: &[u8],
        preview: &SignedTransactionPreview,
    ) -> Result<B256> {
        let (nonce, hash) = (preview.nonce, preview.hash);
        state.reclaimable_gaps.remove(&nonce);
        if state.reserved.get(&nonce) == Some(&hash) {
            state.reserved.remove(&nonce);
        }
        // Commit before the await. Cancellation leaves the same record and
        // nonce floor as a lost response.
        let previous_next = state.next;
        let previous_cached = state.cached;
        let earlier_attempt = state.pending.insert(
            hash,
            PendingTransaction {
                sender: preview.from,
                nonce,
                hash,
            },
        );
        state.next = state.next.max(nonce.saturating_add(1));
        state.cached = true;
        let result = self.broadcast_checked(bytes, hash).await;
        if result
            .as_ref()
            .is_err_and(|e| e.kind == ErrorKind::RpcRejected)
        {
            // Rejecting a retry cannot disprove admission of its earlier attempt.
            state.next = previous_next;
            if earlier_attempt.is_none() {
                state.pending.remove(&hash);
                state.reclaim(nonce);
            }
            state.cached = previous_cached && nonce < previous_next;
        }
        result
    }

    async fn broadcast_checked(&self, bytes: &[u8], hash: B256) -> Result<B256> {
        let response = self
            .provider()
            .send_raw_transaction(bytes)
            .await
            .map_err(|cause| {
                let mut error = super::transport_error(cause, true);
                if error.rpc_code.is_none() {
                    error.kind = ErrorKind::SubmissionUnknown;
                }
                error.with_reference(hash.to_string())
            })?;
        if *response.tx_hash() != hash {
            return Err(Error::new(
                ErrorKind::SubmissionUnknown,
                "RPC returned a different transaction hash",
            )
            .with_reference(hash.to_string()));
        }
        Ok(hash)
    }
}

fn nonce_exhausted() -> Error {
    Error::new(ErrorKind::InvalidInput, "ValueChain sender nonce exhausted")
}
