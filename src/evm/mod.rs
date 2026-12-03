//! ValueChain EVM access through Alloy.
use crate::{Address, B256, Error, ErrorKind, NetworkConfig, Result, U256, transport};

pub use alloy::providers::Provider as AlloyProvider;
use alloy::providers::{DynProvider, Provider, ProviderBuilder};
use alloy::rpc::json_rpc::ErrorPayload;
use alloy::sol;
use alloy::transports::TransportError;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Arc,
};
use tokio::sync::{Mutex, OwnedMutexGuard};

mod transactions;
pub mod vault;

pub use transactions::{
    CLOB_GATEWAY, ContractCall, ContractCall as EvmCall, FeeCaps, FeeEstimate, IClobGateway,
    PendingTransaction, SignedTransaction, SignedTransactionPreview, inspect_signed_transaction,
    trading_deposit,
};

sol! {
    #[sol(rpc)]
    interface IERC20 {
        function decimals() external view returns (uint8);
        function balanceOf(address account) external view returns (uint256);
        function allowance(address owner, address spender) external view returns (uint256);
    }
}

// Each sender holds its own signing lock. Other accounts can sign concurrently.
#[derive(Default)]
struct SenderNonce {
    next: u64,
    cached: bool,
    rpc_pending: u64,
    // Inclusive ranges keep consecutive acknowledgments compact. A rejected raw
    // replacement must not reopen a nonce whose pending record was acknowledged.
    acknowledged: BTreeMap<u64, u64>,
    // Reserved by prepare_signed_call and not yet dispatched.
    reserved: HashMap<u64, B256>,
    reclaimable_gaps: BTreeSet<u64>,
    pending: HashMap<B256, PendingTransaction>,
}
impl SenderNonce {
    fn occupied(&self, nonce: u64) -> bool {
        self.reserved.contains_key(&nonce) || self.pending.values().any(|tx| tx.nonce == nonce)
    }

    fn observe_pending(&mut self, pending: u64) {
        if pending > self.rpc_pending {
            self.rpc_pending = pending;
            self.next = self.next.max(pending);
            self.acknowledged.retain(|_, end| *end >= pending);
            self.reclaimable_gaps.retain(|nonce| *nonce >= pending);
        }
    }

    fn record_acknowledgment(&mut self, nonce: u64) {
        if nonce < self.rpc_pending {
            return;
        }
        let mut start = nonce;
        if let Some((&left, &end)) = self.acknowledged.range(..=nonce).next_back() {
            if nonce <= end {
                return;
            }
            if end + 1 == nonce {
                start = left;
            }
        }
        let end = nonce
            .checked_add(1)
            .and_then(|right| self.acknowledged.remove(&right))
            .unwrap_or(nonce);
        self.acknowledged.insert(start, end);
    }

    fn reclaim(&mut self, nonce: u64) {
        let acknowledged = self
            .acknowledged
            .range(..=nonce)
            .next_back()
            .is_some_and(|(_, end)| nonce <= *end);
        if (self.rpc_pending..self.next).contains(&nonce) && !acknowledged && !self.occupied(nonce)
        {
            self.reclaimable_gaps.insert(nonce);
        }
    }

    fn discard(&mut self, hash: B256) -> bool {
        if let Some((&nonce, _)) = self.reserved.iter().find(|(_, h)| **h == hash) {
            self.reserved.remove(&nonce);
            self.reclaim(nonce);
            true
        } else {
            false
        }
    }
}

type SenderNonces = HashMap<Address, Arc<Mutex<SenderNonce>>>;

#[derive(Clone)]
pub struct EvmClient {
    config: NetworkConfig,
    provider: DynProvider,
    nonces: Arc<Mutex<SenderNonces>>,
}

impl EvmClient {
    pub fn new(config: NetworkConfig) -> Result<Self> {
        Ok(Self::with_http_client(config, transport::client()?))
    }

    pub fn with_http_client(config: NetworkConfig, client: reqwest::Client) -> Self {
        use alloy::{
            rpc::client::RpcClient,
            transports::http::{Http, HttpTransportSettings},
        };
        let http = Http::with_client(client, config.rpc().clone()).with_settings(
            HttpTransportSettings::new().with_max_response_size(config.max_response_bytes()),
        );
        let local = http.guess_local();
        let provider = ProviderBuilder::new().connect_client(RpcClient::new(http, local));
        Self::with_provider(config, provider)
    }

    /// Callers supplying a provider are responsible for its transport response limits.
    pub fn with_provider(config: NetworkConfig, provider: impl Provider + 'static) -> Self {
        Self {
            config,
            provider: provider.erased(),
            nonces: Default::default(),
        }
    }

    pub fn config(&self) -> &NetworkConfig {
        &self.config
    }

    async fn sender_nonce(&self, sender: Address) -> OwnedMutexGuard<SenderNonce> {
        let state = self.nonces.lock().await.entry(sender).or_default().clone();
        state.lock_owned().await
    }

    /// Submitted hashes retained until acknowledged, including attempts whose
    /// response was lost or whose dispatch future was cancelled.
    pub async fn pending_transactions(&self, sender: Address) -> Vec<PendingTransaction> {
        let state = self.nonces.lock().await.get(&sender).cloned();
        match state {
            Some(state) => state.lock().await.pending.values().copied().collect(),
            None => Vec::new(),
        }
    }

    /// Forget a reconciled attempt, or release the reservation of a prepared
    /// transaction whose signed bytes have been discarded without broadcasting.
    pub async fn acknowledge_transaction(&self, sender: Address, hash: B256) {
        let state = self.nonces.lock().await.get(&sender).cloned();
        if let Some(state) = state {
            let mut state = state.lock().await;
            if let Some(tx) = state.pending.remove(&hash) {
                // A reconciled replacement also consumes the original reservation.
                state.reserved.remove(&tx.nonce);
                state.record_acknowledgment(tx.nonce);
            } else {
                state.discard(hash);
            }
        }
    }

    /// Release a local reservation after its unbroadcast signed bytes have been discarded.
    pub async fn discard_reservation(&self, sender: Address, hash: B256) -> bool {
        let entry = self.nonces.lock().await.get(&sender).cloned();
        match entry {
            Some(entry) => entry.lock().await.discard(hash),
            None => false,
        }
    }

    /// Evict idle senders and return the number removed. Prepared reservations
    /// and unacknowledged attempts pin the nonce floor because the RPC pending
    /// count can lag a broadcast. Active and waiting writers also pin their entry.
    pub async fn evict_idle_senders(&self) -> usize {
        let entries = self.nonces.lock().await.clone();
        let mut removed = 0;
        for (sender, entry) in entries {
            let Ok(mut state) = entry.try_lock() else {
                continue;
            };
            if !state.pending.is_empty()
                || !state.reserved.is_empty()
                || !state.reclaimable_gaps.is_empty()
            {
                continue;
            }
            if state.next > 0 {
                let Ok(pending) = self.provider.get_transaction_count(sender).pending().await
                else {
                    continue;
                };
                state.observe_pending(pending);
                if pending < state.next {
                    continue;
                }
            }
            let mut entries = self.nonces.lock().await;
            // Only this snapshot and the registry may own the entry. Waiting writers pin it.
            if Arc::strong_count(&entry) == 2 {
                entries.remove(&sender);
                removed += 1;
            }
        }
        removed
    }

    /// Access standard Ethereum and chain-specific JSON-RPC methods through Alloy.
    pub fn provider(&self) -> &DynProvider {
        &self.provider
    }

    pub async fn check_chain_id(&self) -> Result<u64> {
        let actual = self.provider.get_chain_id().await.map_err(Error::from)?;
        let expected = self.config.network().chain_id();
        if actual != expected {
            return Err(Error::new(
                ErrorKind::NetworkMismatch,
                format!("expected chain ID {expected}, got {actual}"),
            ));
        }
        Ok(actual)
    }

    pub async fn decimals(&self, token: Address) -> Result<u8> {
        IERC20::new(token, &self.provider)
            .decimals()
            .call()
            .await
            .map_err(Error::from)
    }

    pub async fn token_balance(&self, token: Address, account: Address) -> Result<U256> {
        IERC20::new(token, &self.provider)
            .balanceOf(account)
            .call()
            .await
            .map_err(Error::from)
    }

    pub async fn allowance(
        &self,
        token: Address,
        owner: Address,
        spender: Address,
    ) -> Result<U256> {
        IERC20::new(token, &self.provider)
            .allowance(owner, spender)
            .call()
            .await
            .map_err(Error::from)
    }
}

impl From<TransportError> for Error {
    fn from(error: TransportError) -> Self {
        transport_error(error, false)
    }
}

fn transport_error(error: TransportError, broadcast: bool) -> Error {
    match error {
        TransportError::ErrorResp(response) => rpc_rejection(response, broadcast),
        TransportError::NullResp | TransportError::DeserError { .. } => {
            Error::new(ErrorKind::DecodeFailed, "invalid ValueChain RPC response")
        }
        TransportError::LocalUsageError(error) => {
            Error::new(ErrorKind::InvalidInput, error.to_string())
        }
        TransportError::SerError(error) => Error::new(ErrorKind::InvalidInput, error.to_string()),
        TransportError::UnsupportedFeature(feature) => Error::new(
            ErrorKind::RpcRejected,
            format!("unsupported RPC feature: {feature}"),
        ),
        TransportError::Transport(transport) => {
            if let Some(http) = transport.as_http_error() {
                #[derive(serde::Deserialize)]
                struct Envelope {
                    error: ErrorPayload,
                }
                if let Ok(body) = serde_json::from_str::<Envelope>(&http.body) {
                    return rpc_rejection(body.error, broadcast).with_http_status(http.status);
                }
                let kind = if (400..500).contains(&http.status) {
                    ErrorKind::RpcRejected
                } else {
                    ErrorKind::ConnectionFailed
                };
                return Error::new(kind, format!("ValueChain RPC HTTP {}", http.status))
                    .with_http_status(http.status);
            }
            // Alloy's bounded reqwest transport reports this local body error as Custom.
            if transport
                .as_custom()
                .is_some_and(|cause| cause.to_string().starts_with("response body exceeds "))
            {
                return Error::new(
                    ErrorKind::DecodeFailed,
                    "ValueChain RPC response exceeds configured byte limit",
                );
            }
            Error::new(
                ErrorKind::ConnectionFailed,
                "ValueChain RPC connection failed",
            )
        }
    }
}

fn rpc_rejection(response: ErrorPayload, broadcast: bool) -> Error {
    let mut error = Error::new(
        ErrorKind::RpcRejected,
        format!("ValueChain RPC {}: {}", response.code, response.message),
    );
    if broadcast && !admission_rejected(&response) {
        error.kind = ErrorKind::SubmissionUnknown;
    }
    error.rpc_code = Some(response.code);
    let revert = response.as_revert_data().or_else(|| {
        // Execution error code 3 can carry raw revert bytes with a custom message.
        if response.code != 3 {
            return None;
        }
        serde_json::from_str::<alloy::primitives::Bytes>(response.data.as_ref()?.get()).ok()
    });
    error.revert_data = revert.map(|data| data.to_string());
    error
}

impl From<alloy::contract::Error> for Error {
    fn from(error: alloy::contract::Error) -> Self {
        match error {
            alloy::contract::Error::TransportError(inner) => Self::from(inner),
            other => Error::new(ErrorKind::DecodeFailed, other.to_string()),
        }
    }
}

// Only explicit pre-admission errors allow reuse of the sender nonce.
// A proxy failure, "already known", or nonce conflict can follow prior admission.
fn admission_rejected(response: &ErrorPayload) -> bool {
    matches!(response.code, -32602..=-32600)
        || [
            "insufficient funds",
            "intrinsic gas too low",
            "invalid sender",
            "max fee per gas less than block base fee",
            "transaction type not supported",
            "max priority fee per gas higher than max fee per gas",
            "transaction underpriced",
            "exceeds block gas limit",
            "oversized data",
            "gas uint64 overflow",
        ]
        .iter()
        .any(|prefix| response.message.starts_with(prefix))
}
