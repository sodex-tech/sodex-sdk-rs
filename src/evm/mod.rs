//! ValueChain EVM access through Alloy.
use crate::{Address, Error, ErrorKind, NetworkConfig, Result, U256, transport};

pub use alloy::providers::Provider as AlloyProvider;
use alloy::providers::{DynProvider, Provider, ProviderBuilder};
use alloy::rpc::json_rpc::ErrorPayload;
use alloy::sol;
use alloy::transports::TransportError;
use std::{collections::HashMap, sync::Arc};
use tokio::sync::Mutex;

mod transactions;
pub mod vault;

pub use transactions::*;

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
        let provider = ProviderBuilder::new().connect_reqwest(client, config.rpc().clone());
        Self::with_provider(config, provider)
    }

    pub fn with_provider(config: NetworkConfig, provider: impl Provider + 'static) -> Self {
        Self {
            config,
            provider: provider.erased(),
            nonces: Default::default(),
        }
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
                    return rpc_rejection(body.error, broadcast);
                }
                let kind = if (400..500).contains(&http.status) {
                    ErrorKind::RpcRejected
                } else {
                    ErrorKind::ConnectionFailed
                };
                return Error::new(kind, format!("ValueChain RPC HTTP {}", http.status));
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
