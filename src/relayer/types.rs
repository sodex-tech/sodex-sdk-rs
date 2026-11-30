//! Relayer requests and transaction status.
use crate::{Address, B256, Error, ErrorKind, Result};

use alloy::primitives::Bytes;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone)]
pub struct RelayCall {
    pub target: Address,
    pub calldata: Bytes,
    pub integration_id: String,
}

impl RelayCall {
    pub fn preview(&self) -> Result<Value> {
        if self.target.is_zero() || self.calldata.len() < 4 || self.integration_id.trim().is_empty()
        {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "relay needs a target, calldata with selector and integration ID",
            ));
        }
        Ok(
            json!({"target":self.target.to_checksum(None),"calldata":self.calldata,"integration_id":self.integration_id}),
        )
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TransactionStatus {
    pub hash: B256,
    pub status: String,
    pub status_code: i32,
    #[serde(
        default,
        deserialize_with = "replacement_hash",
        skip_serializing_if = "Option::is_none"
    )]
    pub replaced_by_hash: Option<B256>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransactionState {
    Pending,
    Replaced,
    Confirmed,
    ConfirmedFailed,
    Unknown(i32),
}

impl TransactionStatus {
    pub fn state(&self) -> TransactionState {
        match self.status_code {
            1 => TransactionState::Pending,
            2 => TransactionState::Replaced,
            3 => TransactionState::Confirmed,
            4 => TransactionState::ConfirmedFailed,
            code => TransactionState::Unknown(code),
        }
    }
}

fn replacement_hash<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<B256>, D::Error> {
    Option::<String>::deserialize(deserializer)?
        .filter(|hash| !hash.is_empty())
        .map(|hash| hash.parse().map_err(serde::de::Error::custom))
        .transpose()
}

#[derive(Debug, Clone, Serialize)]
pub struct RelayedSubmission {
    pub status: &'static str,
    pub tx_hash: B256,
}
