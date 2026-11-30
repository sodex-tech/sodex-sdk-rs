//! Mainnet Mirror Protocol custody and settlement APIs.
use crate::{
    Address, B256, Error, ErrorKind, NetworkConfig, Result, U256,
    transport::{Gateway, decode_data},
};

use alloy::{
    primitives::Bytes,
    sol_types::{SolType, sol_data},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub mod types;

#[derive(Clone)]
pub struct MirrorClient(Gateway);

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct History<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_time: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_time: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub side: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chain: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coin_symbol: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WithdrawalReference {
    Id(String),
    Transaction(B256),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WithdrawalCommand {
    pub asset: String,
    pub chain: String,
    pub receiver: String,
    pub raw_amount: U256,
    pub route_type: u8,
    pub route_memo: String,
    pub return_to_clob: bool,
}

impl WithdrawalCommand {
    pub fn encode(&self) -> Result<Bytes> {
        if self.asset.trim().is_empty()
            || self.chain.trim().is_empty()
            || self.receiver.trim().is_empty()
            || self.raw_amount.is_zero()
            || self.route_type > 1
        {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "withdrawal needs asset, chain, receiver, positive raw amount and route type 0 or 1",
            ));
        }
        type Arguments = (
            sol_data::String,
            sol_data::String,
            sol_data::String,
            sol_data::Uint<256>,
            sol_data::Uint<8>,
            sol_data::String,
            sol_data::Bool,
        );
        Ok(Arguments::abi_encode_params(&(
            self.asset.clone(),
            self.chain.clone(),
            self.receiver.clone(),
            self.raw_amount,
            self.route_type,
            self.route_memo.clone(),
            self.return_to_clob,
        ))
        .into())
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignedWithdrawal {
    pub cmd_data: Bytes,
    pub nonce: String,
    pub deadline: String,
    pub signature: Bytes,
}

impl MirrorClient {
    pub fn new(config: NetworkConfig) -> Result<Self> {
        config.mainnet_only("Mirror Protocol")?;
        Ok(Self(Gateway::new(config)?))
    }

    pub fn with_http_client(config: NetworkConfig, http: reqwest::Client) -> Result<Self> {
        config.mainnet_only("Mirror Protocol")?;
        Ok(Self(Gateway::with_client(config, http)))
    }

    pub async fn assets(&self, name: Option<&str>) -> Result<Value> {
        let query: Vec<_> = name.map(|name| ("name", name)).into_iter().collect();
        self.0
            .data(self.0.get(&["api", "v1", "asset", "config"], &query)?, None)
            .await
    }

    pub async fn user_status(&self, address: Address) -> Result<Value> {
        self.0
            .data(
                self.0
                    .get(&["api", "v1", "user", &address.to_string(), "status"], &())?,
                None,
            )
            .await
    }

    pub async fn deposit_address(&self, address: Address, chain: &str) -> Result<Value> {
        self.0
            .data(
                self.0.get(
                    &["api", "v1", "user", &address.to_string(), "deposit-address"],
                    &[("chain", chain)],
                )?,
                None,
            )
            .await
    }

    pub async fn asset_configs(&self, name: Option<&str>) -> Result<Vec<types::AssetConfig>> {
        decode_data(self.assets(name).await?)
    }

    pub async fn account_status(&self, address: Address) -> Result<types::UserStatus> {
        decode_data(self.user_status(address).await?)
    }

    pub async fn chain_deposit_address(
        &self,
        address: Address,
        chain: &str,
    ) -> Result<types::UserDepositAddress> {
        decode_data(self.deposit_address(address, chain).await?)
    }

    pub async fn transfer_history(
        &self,
        address: Address,
        query: &History<'_>,
    ) -> Result<types::DepositWithdrawalHistory> {
        decode_data(self.history(address, query).await?)
    }

    pub async fn deposit_transfer_status(
        &self,
        chain: &str,
        tx_hash: &str,
    ) -> Result<types::TransferStatus> {
        decode_data(self.deposit_status(chain, tx_hash).await?)
    }

    pub async fn withdrawal_transfer_status(
        &self,
        chain: &str,
        reference: &WithdrawalReference,
    ) -> Result<types::TransferStatus> {
        decode_data(self.withdrawal_status(chain, reference).await?)
    }

    pub async fn create_deposit_address(
        &self,
        address: Address,
        chain: Option<&str>,
    ) -> Result<Value> {
        let (endpoint, body) = match chain {
            Some(chain) => ("deposit-address", json!({"chain":chain})),
            None => ("deposit-addresses", json!({})),
        };
        let reference = format!("{address}:{}", chain.unwrap_or("all"));
        self.0
            .data(
                self.0.post(
                    &["api", "v1", "user", &address.to_string(), endpoint],
                    &body,
                )?,
                Some(&reference),
            )
            .await
    }

    pub async fn history(&self, address: Address, query: &History<'_>) -> Result<Value> {
        if query.limit.is_some_and(|limit| !(1..=10).contains(&limit)) {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "Mirror history limit must be between 1 and 10",
            ));
        }
        self.0
            .data(
                self.0.get(
                    &[
                        "api",
                        "v1",
                        "user",
                        &address.to_string(),
                        "deposit-withdrawals",
                    ],
                    query,
                )?,
                None,
            )
            .await
    }

    pub async fn deposit_status(&self, chain: &str, tx_hash: &str) -> Result<Value> {
        self.0
            .data(
                self.0.get(
                    &["api", "v1", "user", "deposit", "status"],
                    &[("chain", chain), ("txHash", tx_hash)],
                )?,
                None,
            )
            .await
    }

    pub async fn withdrawal_status(
        &self,
        chain: &str,
        reference: &WithdrawalReference,
    ) -> Result<Value> {
        let query = match reference {
            WithdrawalReference::Id(id) => ("withdrawId", id.clone()),
            WithdrawalReference::Transaction(hash) => ("txHash", hash.to_string()),
        };
        self.0
            .data(
                self.0.get(
                    &["api", "v1", "user", "withdraw", "status"],
                    &[("chain", chain.to_owned()), query],
                )?,
                None,
            )
            .await
    }

    pub async fn submit_withdrawal(
        &self,
        address: Address,
        signed: &SignedWithdrawal,
    ) -> Result<Value> {
        if signed.signature.len() != 65
            || signed.cmd_data.is_empty()
            || signed.nonce.parse::<U256>().is_err()
            || signed.deadline.parse::<U256>().is_err()
        {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "invalid signed Mirror withdrawal",
            ));
        }
        let reference = format!("{address}:{}", signed.nonce);
        let data = self
            .0
            .data(
                self.0.post(
                    &["api", "v1", "user", &address.to_string(), "evm-withdraw"],
                    signed,
                )?,
                Some(&reference),
            )
            .await?;
        if data["txHash"]
            .as_str()
            .and_then(|s| s.parse::<B256>().ok())
            .is_none()
        {
            return Err(Error::new(
                ErrorKind::SubmissionUnknown,
                "Mirror returned no transaction hash",
            )
            .with_reference(reference));
        }
        Ok(data)
    }
}

#[cfg(feature = "evm")]
mod permit {
    use super::*;

    use crate::{Network, evm::EvmClient, trading::signing::Signer};

    use alloy::{
        primitives::{address, aliases::U192},
        sol,
    };

    sol! {
        #[sol(rpc)]
        interface ICallForPermit {
            function nonces(address owner, uint192 key) external view returns (uint256);
            function hashCallForPermit(address to, string cmdType, bytes cmdData, uint256 nonce, uint256 deadline) external view returns (bytes32);
        }
    }

    const PERMIT: Address = address!("890B7D142841065E64E5f94a455876e6352A7801");

    const TARGET: Address = address!("441BDb33C7d6DC49f627a42c3d71671D50DC2e94");

    impl WithdrawalCommand {
        pub async fn sign(
            &self,
            evm: &EvmClient,
            signer: &impl Signer,
            deadline: U256,
        ) -> Result<SignedWithdrawal> {
            let chain = evm.check_chain_id().await?;
            if chain != Network::Mainnet.chain_id() {
                return Err(Error::new(
                    ErrorKind::UnsupportedNetwork,
                    "Mirror withdrawals require mainnet",
                ));
            }
            let cmd_data = self.encode()?;
            let contract = ICallForPermit::new(PERMIT, evm.provider());
            let nonce = contract
                .nonces(signer.address(), U192::ZERO)
                .call()
                .await
                .map_err(|_| {
                    Error::new(
                        ErrorKind::ConnectionFailed,
                        "cannot read Mirror permit nonce",
                    )
                })?;
            let hash = contract
                .hashCallForPermit(
                    TARGET,
                    "WithdrawToken".into(),
                    cmd_data.clone(),
                    nonce,
                    deadline,
                )
                .call()
                .await
                .map_err(|_| {
                    Error::new(
                        ErrorKind::ConnectionFailed,
                        "cannot read Mirror permit digest",
                    )
                })?;
            let signature = signer
                .sign_hash(&hash)
                .await
                .map_err(|_| Error::new(ErrorKind::SigningFailed, "cannot sign Mirror permit"))?;
            Ok(SignedWithdrawal {
                cmd_data,
                nonce: nonce.to_string(),
                deadline: deadline.to_string(),
                signature: signature.as_bytes().to_vec().into(),
            })
        }
    }
}
