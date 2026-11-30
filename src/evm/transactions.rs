use super::EvmClient;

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

    /// Fill fees using ValueChain's suggested priority fee as a floor, then sign
    /// and broadcast with the locally calculated hash. Clone and reuse one client for
    /// concurrent calls. Its nonce cache is independent of other client instances.
    /// Reconcile outstanding hashes before recreating a client to refresh a stale nonce.
    pub async fn send_call(&self, call: &ContractCall, wallet: EthereumWallet) -> Result<B256> {
        let chain_id = self.check_chain_id().await?;
        let from = call
            .from
            .unwrap_or_else(|| NetworkWallet::<Ethereum>::default_signer_address(&wallet));
        if wallet.signer_by_address(from).is_none() {
            return Err(Error::new(
                ErrorKind::SigningFailed,
                "wallet has no signer for the transaction sender",
            ));
        }
        let mut fees = self
            .provider()
            .estimate_eip1559_fees()
            .await
            .map_err(Error::from)?;
        let suggested_tip = self
            .provider()
            .get_max_priority_fee_per_gas()
            .await
            .map_err(Error::from)?;
        if suggested_tip > fees.max_priority_fee_per_gas {
            // Preserve the estimator's base-fee headroom when increasing the tip.
            let increase = suggested_tip - fees.max_priority_fee_per_gas;
            fees.max_fee_per_gas = fees.max_fee_per_gas.checked_add(increase).ok_or_else(|| {
                Error::new(
                    ErrorKind::InvalidInput,
                    "ValueChain fee estimate exceeds supported range",
                )
            })?;
            fees.max_priority_fee_per_gas = suggested_tip;
        }
        let mut request = call.request();
        request.max_fee_per_gas = Some(fees.max_fee_per_gas);
        request.max_priority_fee_per_gas = Some(fees.max_priority_fee_per_gas);
        request.from = Some(from);
        // Simulate before reserving a nonce. A revert must not leave a gap.
        request.gas = Some(
            self.provider()
                .estimate_gas(request.clone())
                .await
                .map_err(Error::from)?,
        );
        let sender = self.nonces.lock().await.entry(from).or_default().clone();
        let mut next_nonce = sender.lock().await;
        let nonce = if next_nonce.cached {
            next_nonce.next
        } else {
            self.provider()
                .get_transaction_count(from)
                .pending()
                .await
                .map_err(Error::from)?
                .max(next_nonce.next)
        };
        let following = nonce.checked_add(1).ok_or_else(|| {
            Error::new(ErrorKind::InvalidInput, "ValueChain sender nonce exhausted")
        })?;
        request.chain_id = Some(chain_id);
        request.nonce = Some(nonce);
        let transaction = NetworkWallet::<Ethereum>::sign_request(&wallet, request)
            .await
            .map_err(|error| Error::new(ErrorKind::SigningFailed, error.to_string()))?;
        let bytes = transaction.encoded_2718();
        let preview = inspect_signed_transaction(self.config.network(), &bytes)?;
        if preview.from != from {
            return Err(Error::new(
                ErrorKind::SigningFailed,
                "unexpected ValueChain signer",
            ));
        }
        // Commit immediately before dispatch. Signing errors and cancellation while
        // waiting for the signer release the lock without consuming the nonce.
        next_nonce.next = following;
        next_nonce.cached = true;
        let result = self.broadcast_checked(&bytes, preview.hash).await;
        if result
            .as_ref()
            .is_err_and(|e| e.kind == ErrorKind::RpcRejected)
        {
            // Refresh against pending state without reusing an earlier ambiguous nonce.
            next_nonce.next = nonce;
            next_nonce.cached = false;
        }
        result
    }

    /// Validates the signed chain and calculates the hash before broadcasting once.
    pub async fn broadcast(&self, bytes: &[u8]) -> Result<B256> {
        let preview = inspect_signed_transaction(self.config.network(), bytes)?;
        self.check_chain_id().await?;
        self.broadcast_checked(bytes, preview.hash).await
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
