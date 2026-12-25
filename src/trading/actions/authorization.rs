//! Universal-domain authorizations that apply to Spot and Perps.
use super::{
    kind::ActionKind,
    orders::validation::{invalid, validate_account, validate_identifier},
    prepared::PreparedAction,
};

use crate::trading::signing::Signer;
use crate::{Address, B256, Error, ErrorKind, Market, Network, Result};

use alloy::{
    primitives::{Bytes, hex},
    sol,
    sol_types::{SolStruct, eip712_domain},
};
use serde::Serialize;
use serde_json::{Value, json};

sol! {
    // Nova selects this type when the SDK sends X-API-Chain.
    struct UserSignedAddAPIKeyAction {
        uint64 chainID;
        uint64 nonce;
        uint64 accountID;
        string name;
        uint8 keyType;
        bytes publicKey;
        uint64 expiresAt;
    }
    struct AddAPIKeyWithBuilder {
        uint64 chainID;
        uint64 nonce;
        uint64 accountID;
        string name;
        uint8 keyType;
        bytes publicKey;
        uint64 expiresAt;
        uint64 builderID;
        uint64 maxFeeRate;
    }
    struct UserSignedAddPermissionedAPIKeyAction {
        uint64 chainID;
        uint64 nonce;
        uint64 accountID;
        string name;
        uint8 keyType;
        bytes publicKey;
        uint64 expiresAt;
        uint64 permissions;
    }
    struct ApproveBuilderFeeAction {
        uint64 chainID;
        uint64 nonce;
        uint64 accountID;
        uint64 builderID;
        uint64 maxFeeRate;
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BuilderApproval {
    pub id: u64,
    /// Maximum fee in tenths of a basis point.
    pub fee: u64,
}

impl BuilderApproval {
    pub(in crate::trading) fn validate(self) -> Result<()> {
        validate_account(self.id)?;
        if self.fee > 2000 {
            return Err(invalid(
                "maximum builder fee must be at most 2000 tenths of a basis point",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy)]
pub enum KeyPolicy {
    Standard,
    Builder(BuilderApproval),
    /// Set permission bits disable the matching capability.
    DisabledPermissions(u64),
}

#[derive(Debug, Clone)]
pub struct RegisterKey {
    pub account_id: u64,
    pub name: String,
    pub public_key: Address,
    pub expires_at: u64,
    pub policy: KeyPolicy,
}

#[derive(Debug, Clone)]
pub enum Authorization {
    Register(RegisterKey),
    Builder {
        account_id: u64,
        approval: BuilderApproval,
    },
}

impl Authorization {
    pub fn preview(&self, network: Network, owner: Address) -> Result<Value> {
        if owner.is_zero() {
            return Err(invalid("authorization owner must be a nonzero address"));
        }
        Ok(
            json!({"status":"preview","network":network,"owner":owner,"action":self.action_name(),"body":self.body()?}),
        )
    }

    pub fn digest(&self, network: Network, signature_chain_id: u64, nonce: u64) -> Result<B256> {
        let _ = self.body()?;
        let chain_id = network.chain_id();
        let domain = eip712_domain! {
            name: "universal", version: "1", chain_id: signature_chain_id, verifying_contract: Address::ZERO,
        };
        Ok(match self {
            Self::Register(req) => {
                let public_key = Bytes::copy_from_slice(req.public_key.as_slice());
                match req.policy {
                    KeyPolicy::Standard => UserSignedAddAPIKeyAction {
                        chainID: chain_id,
                        nonce,
                        accountID: req.account_id,
                        name: req.name.clone(),
                        keyType: 1,
                        publicKey: public_key,
                        expiresAt: req.expires_at,
                    }
                    .eip712_signing_hash(&domain),
                    KeyPolicy::Builder(builder) => AddAPIKeyWithBuilder {
                        chainID: chain_id,
                        nonce,
                        accountID: req.account_id,
                        name: req.name.clone(),
                        keyType: 1,
                        publicKey: public_key,
                        expiresAt: req.expires_at,
                        builderID: builder.id,
                        maxFeeRate: builder.fee,
                    }
                    .eip712_signing_hash(&domain),
                    KeyPolicy::DisabledPermissions(permissions) => {
                        UserSignedAddPermissionedAPIKeyAction {
                            chainID: chain_id,
                            nonce,
                            accountID: req.account_id,
                            name: req.name.clone(),
                            keyType: 1,
                            publicKey: public_key,
                            expiresAt: req.expires_at,
                            permissions,
                        }
                        .eip712_signing_hash(&domain)
                    }
                }
            }
            Self::Builder {
                account_id,
                approval,
            } => ApproveBuilderFeeAction {
                chainID: chain_id,
                nonce,
                accountID: *account_id,
                builderID: approval.id,
                maxFeeRate: approval.fee,
            }
            .eip712_signing_hash(&domain),
        })
    }

    pub async fn sign(
        &self,
        network: Network,
        signature_chain_id: u64,
        nonce: u64,
        signer: &impl Signer,
    ) -> Result<String> {
        let signature = signer
            .sign_hash(&self.digest(network, signature_chain_id, nonce)?)
            .await
            .map_err(|_| {
                Error::new(
                    ErrorKind::SigningFailed,
                    "could not sign universal Trading authorization",
                )
            })?;
        let mut bytes = [0; 66];
        bytes[0] = 2;
        bytes[1..].copy_from_slice(&signature.as_rsy());
        Ok(hex::encode_prefixed(bytes))
    }

    pub(in crate::trading) fn action_name(&self) -> &'static str {
        match self {
            Self::Register(_) => "register_api_key",
            Self::Builder { .. } => "approve_builder_fee",
        }
    }

    pub(in crate::trading) fn body(&self) -> Result<Value> {
        match self {
            Self::Register(req) => {
                validate_account(req.account_id)?;
                validate_key_name(&req.name)?;
                if req.public_key.is_zero() {
                    return Err(invalid("API key public address must be nonzero"));
                }
                let mut body = json!({"accountID":req.account_id,"name":req.name,"type":1,
                    "publicKey":req.public_key,"expiresAt":req.expires_at});
                match req.policy {
                    KeyPolicy::Standard => {}
                    KeyPolicy::Builder(builder) => {
                        builder.validate()?;
                        body["builder"] = json!({"id":builder.id,"fee":builder.fee});
                    }
                    KeyPolicy::DisabledPermissions(mask) => {
                        if mask > 15 || mask & 3 == 0 {
                            return Err(invalid(
                                "permissions must use documented bits and disable TRADE, CANCEL or both",
                            ));
                        }
                        body["permissions"] = json!(mask);
                    }
                }
                Ok(body)
            }
            Self::Builder {
                account_id,
                approval,
            } => {
                validate_account(*account_id)?;
                approval.validate()?;
                Ok(
                    json!({"accountID":account_id,"builderID":approval.id,"maxFeeRate":approval.fee}),
                )
            }
        }
    }
}

pub fn prepare_revoke_key(
    network: Network,
    market: Market,
    account_id: u64,
    name: &str,
) -> Result<PreparedAction> {
    validate_account(account_id)?;
    validate_key_name(name)?;
    #[derive(Serialize)]
    struct Revoke<'a> {
        #[serde(rename = "accountID")]
        account_id: u64,
        name: &'a str,
    }
    PreparedAction::new(
        network,
        market,
        ActionKind::RevokeApiKey,
        Revoke { account_id, name },
        json!({"account_id":account_id, "api_key_name":name}),
        name.to_owned(),
    )
}

pub(crate) fn validate_key_name(name: &str) -> Result<()> {
    validate_identifier(name)?;
    if name == "default" {
        return Err(invalid("default is a reserved API key name"));
    }
    Ok(())
}
