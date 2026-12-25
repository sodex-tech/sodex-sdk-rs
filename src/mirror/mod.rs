//! Mainnet Mirror Protocol custody and settlement APIs.
use crate::{Address, B256, Error, ErrorKind, Network, Result, U256};
#[cfg(feature = "http")]
use crate::{
    NetworkConfig,
    transport::{Gateway, decode_data},
};

use alloy::{
    primitives::{Bytes, address},
    sol_types::{SolStruct, SolValue, eip712_domain},
};
use serde::{Deserialize, Serialize};
#[cfg(feature = "http")]
use serde_json::{Value, json};

mod refund;
pub mod types;

const PERMIT: Address = address!("890B7D142841065E64E5f94a455876e6352A7801");
const TARGET: Address = address!("441BDb33C7d6DC49f627a42c3d71671D50DC2e94");

mod typed_data {
    alloy::sol! {
        struct WithdrawToken {
            string coinSymbol;
            string chain;
            string receiver;
            uint256 amount;
            uint8 withdrawType;
            string memo;
            bool failedBackToClob;
        }

        struct CallForPermit {
            address to;
            WithdrawToken cmd;
            uint256 nonce;
            uint256 deadline;
        }
    }
}

#[cfg(feature = "http")]
#[derive(Clone)]
pub struct MirrorClient(Gateway);

#[cfg(feature = "http")]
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

#[cfg(feature = "http")]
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
    fn withdraw_token(&self) -> Result<typed_data::WithdrawToken> {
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
        Ok(typed_data::WithdrawToken {
            coinSymbol: self.asset.clone(),
            chain: self.chain.clone(),
            receiver: self.receiver.clone(),
            amount: self.raw_amount,
            withdrawType: self.route_type,
            memo: self.route_memo.clone(),
            failedBackToClob: self.return_to_clob,
        })
    }

    pub fn encode(&self) -> Result<Bytes> {
        Ok(self.withdraw_token()?.abi_encode_params().into())
    }

    /// Compute the EIP-712 digest for a validated mainnet Mirror withdrawal, offline.
    /// The domain is `SoDexTokenCallForPermit` version `1.0.0` on chain `286623`.
    pub fn permit_digest(&self, nonce: U256, deadline: U256) -> Result<B256> {
        let permit = typed_data::CallForPermit {
            to: TARGET,
            cmd: self.withdraw_token()?,
            nonce,
            deadline,
        };
        let domain = eip712_domain! {
            name: "SoDexTokenCallForPermit",
            version: "1.0.0",
            chain_id: Network::Mainnet.chain_id(),
            verifying_contract: PERMIT,
        };
        Ok(permit.eip712_signing_hash(&domain))
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignedWithdrawal {
    /// Signing address retained locally for checking the withdrawal route.
    #[serde(skip)]
    pub owner: Option<Address>,
    pub cmd_data: Bytes,
    pub nonce: String,
    pub deadline: String,
    pub signature: Bytes,
}

#[cfg(feature = "http")]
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

    /// Submit a saved signature. Track completion by the original deposit hash and event index.
    pub async fn submit_deposit_refund(
        &self,
        signed: &types::SignedDepositRefund,
    ) -> Result<types::DepositRefundResponse> {
        signed.validate()?;
        let reference = format!(
            "{}:{}:{}",
            signed.refund.chain, signed.refund.tx_hash, signed.refund.event_index
        );
        let envelope = self
            .0
            .envelope(
                self.0
                    .post(&["api", "v1", "user", "deposit", "refund"], signed)?,
                Some(&reference),
            )
            .await?;
        // The gateways preserve Mirror's business rejection as a string code.
        // Forwarding failures are generated by the gateway with a numeric code.
        if envelope["code"].as_str() == Some("-1") {
            let message = envelope["message"]
                .as_str()
                .unwrap_or("Mirror rejected refund");
            return Err(Error::new(ErrorKind::BusinessRejected, message).with_reference(reference));
        }
        let data = Gateway::decode_envelope_with(envelope, Some(&reference), |code, message| {
            // Forwarding failures and missing receipts leave Mirror execution unknown.
            code == -1
                && (message == "missing Mirror response data"
                    || message.starts_with("send Mirror request:"))
        })?;
        if !data.is_object() {
            return Err(Error::new(
                ErrorKind::SubmissionUnknown,
                "Mirror refund response is missing its data object",
            )
            .with_reference(reference));
        }
        Ok(types::DepositRefundResponse {})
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
        if signed.owner.is_some_and(|owner| owner != address) {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "withdrawal owner differs from signing address",
            ));
        }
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
        let envelope = self
            .0
            .envelope(
                self.0.post(
                    &["api", "v1", "user", &address.to_string(), "evm-withdraw"],
                    signed,
                )?,
                Some(&reference),
            )
            .await?;
        let data = Gateway::decode_envelope_with(envelope, Some(&reference), |code, message| {
            code == -1 && permit_relay_outcome_unknown(message)
        })?;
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

#[cfg(feature = "http")]
fn permit_relay_outcome_unknown(message: &str) -> bool {
    let Some(detail) = message.strip_prefix("internal error:") else {
        return false;
    };
    let detail = detail.trim().to_ascii_lowercase();
    // The Gateway drops the upstream status on a non-2xx permit relay response.
    if matches!(
        detail.as_str(),
        "failed to request" | "call for permit request failed"
    ) {
        return true;
    }
    let reason = detail
        .strip_prefix("call for permit request failed: ")
        .unwrap_or(&detail);
    let transport_failure = [
        "transport",
        "decode",
        "unmarshal",
        "unexpected status",
        "5xx",
        "timeout",
        "timed out",
        "deadline exceeded",
        "connection",
        "bad gateway",
        "service unavailable",
        "internal server error",
    ]
    .iter()
    .any(|marker| reason.contains(marker))
        || reason
            .split(|c: char| !c.is_ascii_alphabetic())
            .any(|word| matches!(word, "read" | "eof"));
    // A bare status or an HTTP/status diagnostic can carry a numeric 5xx.
    // Numbers inside business reasons (e.g. a rejected nonce) are unrelated.
    let http_status =
        reason.starts_with('5') || reason.contains("status") || reason.contains("http");
    transport_failure
        || (http_status
            && reason
                .split(|c: char| !c.is_ascii_alphanumeric())
                .any(|word| {
                    word.parse::<u16>()
                        .is_ok_and(|code| (500..600).contains(&code))
                }))
}

#[cfg(feature = "evm")]
mod permit {
    use super::*;

    use crate::{evm::EvmClient, trading::signing::Signer};

    use alloy::{primitives::aliases::U192, sol};

    sol! {
        #[sol(rpc)]
        interface ICallForPermit {
            function nonces(address owner, uint192 key) external view returns (uint256);
            function hashCallForPermit(address to, string cmdType, bytes cmdData, uint256 nonce, uint256 deadline) external view returns (bytes32);
        }
    }

    impl WithdrawalCommand {
        /// Sign the [local permit digest](Self::permit_digest) after checking the RPC chain ID
        /// and matching the digest against the permit contract's `hashCallForPermit` result.
        pub async fn sign(
            &self,
            evm: &EvmClient,
            signer: &impl Signer,
            deadline: U256,
        ) -> Result<SignedWithdrawal> {
            self.sign_with_verifier(evm, signer, deadline, |_, _, _, _| Ok(()))
                .await
        }

        /// Cross-check the [local permit digest](Self::permit_digest) against `hashCallForPermit`.
        /// A zero or mismatched RPC digest returns [`ErrorKind::SigningFailed`] before the
        /// caller's verifier runs. The signer is invoked only after the verifier accepts
        /// the digest, nonce, deadline and encoded command.
        pub async fn sign_with_verifier(
            &self,
            evm: &EvmClient,
            signer: &impl Signer,
            deadline: U256,
            verify: impl FnOnce(B256, U256, U256, &Bytes) -> Result<()>,
        ) -> Result<SignedWithdrawal> {
            evm.config().mainnet_only("Mirror withdrawal")?;
            evm.check_chain_id().await?;
            let cmd_data = self.encode()?;
            let contract = ICallForPermit::new(PERMIT, evm.provider());
            let owner = signer.address();
            let nonce = contract
                .nonces(owner, U192::ZERO)
                .call()
                .await
                .map_err(|cause| {
                    let mut error = Error::from(cause);
                    error.message = format!("cannot read Mirror permit nonce: {}", error.message);
                    error
                })?;
            let expected_digest = self.permit_digest(nonce, deadline)?;
            let rpc_digest = contract
                .hashCallForPermit(
                    TARGET,
                    "WithdrawToken".into(),
                    cmd_data.clone(),
                    nonce,
                    deadline,
                )
                .call()
                .await
                .map_err(|cause| {
                    let mut error = Error::from(cause);
                    error.message = format!("cannot read Mirror permit digest: {}", error.message);
                    error
                })?;
            if rpc_digest == B256::ZERO {
                return Err(Error::new(
                    ErrorKind::SigningFailed,
                    "Mirror RPC returned a zero permit digest",
                ));
            }
            if rpc_digest != expected_digest {
                return Err(Error::new(
                    ErrorKind::SigningFailed,
                    format!(
                        "Mirror RPC permit digest {rpc_digest} differs from local digest {expected_digest}"
                    ),
                ));
            }
            verify(expected_digest, nonce, deadline, &cmd_data)?;
            let signature = signer
                .sign_hash(&expected_digest)
                .await
                .map_err(|_| Error::new(ErrorKind::SigningFailed, "cannot sign Mirror permit"))?;
            Ok(SignedWithdrawal {
                owner: Some(owner),
                cmd_data,
                nonce: nonce.to_string(),
                deadline: deadline.to_string(),
                signature: signature.as_bytes().to_vec().into(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirror_digest_matches_openzeppelin_hash_typed_data_v4() {
        use alloy::{
            primitives::{address, b256, keccak256},
            sol_types::SolValue,
        };

        // Reproduce the contract's abi.encode steps without using Alloy's EIP-712 structs.
        let domain_type =
            "EIP712Domain(string name,string version,uint256 chainId,address verifyingContract)";
        let domain_separator = keccak256(
            (
                keccak256(domain_type),
                keccak256("SoDexTokenCallForPermit"),
                keccak256("1.0.0"),
                U256::from(286623),
                address!("890B7D142841065E64E5f94a455876e6352A7801"),
            )
                .abi_encode(),
        );
        let withdraw_type = "WithdrawToken(string coinSymbol,string chain,string receiver,uint256 amount,uint8 withdrawType,string memo,bool failedBackToClob)";
        let cmd_hash = keccak256(
            (
                keccak256(withdraw_type),
                keccak256("USDC"),
                keccak256("BASE_ETH"),
                keccak256("receiver:tag"),
                U256::from(7),
                U256::ONE, // ABI word for uint8(1)
                keccak256("bridge:α"),
                true,
            )
                .abi_encode(),
        );
        let call_type = format!(
            "CallForPermit(address to,WithdrawToken cmd,uint256 nonce,uint256 deadline){withdraw_type}"
        );
        let nonce = U256::from(11);
        let deadline = U256::from(1_800_000_000);
        let struct_hash = keccak256(
            (
                keccak256(call_type),
                address!("441BDb33C7d6DC49f627a42c3d71671D50DC2e94"),
                cmd_hash,
                nonce,
                deadline,
            )
                .abi_encode(),
        );
        let digest = keccak256(
            [
                &[0x19, 0x01],
                domain_separator.as_slice(),
                struct_hash.as_slice(),
            ]
            .concat(),
        );
        assert_eq!(
            digest,
            b256!("5d029ddc964f2c1baa9152d30c11fd5872d06e13af4a0a341df15e1ab60195a8")
        );
        let command = WithdrawalCommand {
            asset: "USDC".into(),
            chain: "BASE_ETH".into(),
            receiver: "receiver:tag".into(),
            raw_amount: U256::from(7),
            route_type: 1,
            route_memo: "bridge:α".into(),
            return_to_clob: true,
        };
        assert_eq!(command.permit_digest(nonce, deadline).unwrap(), digest);
    }
}
