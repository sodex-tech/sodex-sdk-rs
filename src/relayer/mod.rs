//! SoDEX's allowlisted ValueChain transaction relayer.
use crate::{B256, Error, ErrorKind, NetworkConfig, Result, transport::Gateway};

use alloy::primitives::keccak256;
use serde_json::Value;

pub mod types;

pub use types::{RelayCall, RelayedSubmission, TransactionState, TransactionStatus};

#[derive(Clone)]
pub struct RelayerClient(Gateway);

impl RelayerClient {
    pub fn new(config: NetworkConfig) -> Result<Self> {
        config.mainnet_only("Relayer")?;
        Ok(Self(Gateway::new(config)?))
    }

    pub fn with_http_client(config: NetworkConfig, http: reqwest::Client) -> Result<Self> {
        config.mainnet_only("Relayer")?;
        Ok(Self(Gateway::with_client(config, http)))
    }

    pub async fn submit(&self, call: &RelayCall) -> Result<B256> {
        let body = call.preview()?;
        // The protocol assigns a hash on success. This fingerprint identifies a local attempt
        // when no remote hash comes back. It is not a Relayer status identifier.
        let fingerprint = format!("local:{}", keccak256(body.to_string()));
        let envelope = self
            .0
            .envelope(
                self.0.post(&["api", "v1", "relayer", "tx"], &body)?,
                Some(&fingerprint),
            )
            .await?;
        let result = result(envelope, Some(&fingerprint))?;
        parse_hash(&result).ok_or_else(|| {
            Error::new(
                ErrorKind::SubmissionUnknown,
                "Relayer returned no transaction hash",
            )
            .with_reference(fingerprint)
        })
    }

    pub async fn status(&self, hash: B256) -> Result<Value> {
        let envelope = self
            .0
            .envelope(
                self.0.get(
                    &["api", "v1", "relayer", "tx", "status"],
                    &[("tx_hash", hash.to_string())],
                )?,
                None,
            )
            .await?;
        let data = result(envelope, None)?;
        if data["hash"]
            .as_str()
            .and_then(|value| value.parse::<B256>().ok())
            != Some(hash)
        {
            return Err(Error::new(
                ErrorKind::DecodeFailed,
                "Relayer status did not identify the requested transaction",
            )
            .with_reference(hash.to_string()));
        }
        Ok(data)
    }

    /// Decode the transaction-status result. A missing or empty replacement hash becomes `None`.
    pub async fn transaction_status(&self, hash: B256) -> Result<TransactionStatus> {
        crate::transport::decode_data(self.status(hash).await?)
    }
}

fn result(mut envelope: Value, reference: Option<&str>) -> Result<Value> {
    match envelope["status"].as_str() {
        Some("1") => envelope
            .get_mut("result")
            .map(Value::take)
            .ok_or_else(|| indeterminate(reference, "Relayer response is missing result")),
        Some("500") if reference.is_none() => Err(Error::new(
            ErrorKind::ConnectionFailed,
            "Relayer internal error",
        )),
        Some("500") => Err(indeterminate(reference, "Relayer internal error")),
        Some(status) => {
            let message = envelope["message"].as_str().unwrap_or("request rejected");
            let error = Error::new(
                ErrorKind::BusinessRejected,
                format!("relayer status {status}: {message}"),
            );
            Err(if let Some(reference) = reference {
                error.with_reference(reference)
            } else {
                error
            })
        }
        None => Err(indeterminate(
            reference,
            "Relayer response is missing a string status",
        )),
    }
}

fn indeterminate(reference: Option<&str>, message: &str) -> Error {
    match reference {
        Some(reference) => {
            Error::new(ErrorKind::SubmissionUnknown, message).with_reference(reference)
        }
        None => Error::new(ErrorKind::DecodeFailed, message),
    }
}

fn parse_hash(value: &Value) -> Option<B256> {
    value["tx_hash"].as_str()?.parse().ok()
}
