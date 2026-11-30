use super::{ContractCall, EvmClient};

use crate::{Address, B256, Error, ErrorKind, Result, U256, trading::signing::Signer};

use alloy::{
    primitives::{Bytes, keccak256},
    sol,
    sol_types::{SolCall, SolStruct},
};
use serde::Serialize;
use serde_json::Value;

sol!(
    #[sol(rpc)]
    "abi/WealthVault.sol"
);

sol! {
    struct Permit {
        address owner;
        address spender;
        uint256 value;
        uint256 nonce;
        uint256 deadline;
    }

    struct RequestDeposit {
        address owner;
        uint256 assets;
        uint256 nonce;
        uint256 deadline;
        bytes32 referral;
    }

    struct RequestRedeem {
        address owner;
        uint256 shares;
        uint256 nonce;
        uint256 deadline;
        bytes32 referral;
    }
}

/// Fee attribution for a direct Wealth vault request. Rates use units of 1/100,000.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuilderFeeData {
    pub builder: Address,
    pub fee_rate: u16,
    /// Zero preserves the current approval.
    pub max_fee_rate: u16,
}

impl BuilderFeeData {
    pub fn encode(self) -> Result<B256> {
        if self.max_fee_rate > 2000 || (self.builder.is_zero() && self.max_fee_rate != 0) {
            return Err(invalid("invalid Wealth builder approval"));
        }
        let mut bytes = [0u8; 32];
        bytes[8..10].copy_from_slice(&self.max_fee_rate.to_be_bytes());
        bytes[10..12].copy_from_slice(&self.fee_rate.to_be_bytes());
        bytes[12..].copy_from_slice(self.builder.as_slice());
        Ok(B256::from(bytes))
    }
    pub fn decode(packed: B256) -> Result<Self> {
        if packed[..8] != [0; 8] {
            return Err(invalid("reserved builder fee bits must be zero"));
        }
        Ok(Self {
            builder: Address::from_slice(&packed[12..]),
            fee_rate: u16::from_be_bytes([packed[10], packed[11]]),
            max_fee_rate: u16::from_be_bytes([packed[8], packed[9]]),
        })
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Vault {
    pub address: Address,
    pub asset: Address,
}

#[derive(Debug, Clone, Serialize)]
pub struct VaultInfo {
    #[serde(flatten)]
    pub vault: Vault,
    pub min_deposit: U256,
    pub min_redeem_shares: U256,
    pub next_deposit_request_id: U256,
}

#[derive(Debug, Clone, Copy)]
pub enum DirectVaultAction {
    Approve {
        amount: U256,
    },
    Deposit {
        assets: U256,
        receiver: Address,
        builder_fee: B256,
        referral: B256,
    },
    Redeem {
        shares: U256,
        receiver: Address,
        builder_fee: B256,
        referral: B256,
    },
    ClaimDeposit {
        receiver: Address,
        id: U256,
    },
    ClaimRedeem {
        receiver: Address,
        id: U256,
    },
    ClaimDelayedRedeem {
        receiver: Address,
        id: U256,
    },
}

impl Vault {
    pub fn from_fund(fund: &Value) -> Result<Self> {
        if fund["fundType"] != "escrow_vault" {
            return Err(invalid("fund must use a ValueChain escrow vault"));
        }
        let get = |field| {
            fund["contracts"][field]
                .as_str()
                .and_then(|value| value.parse::<Address>().ok())
                .filter(|address| !address.is_zero())
                .ok_or_else(|| {
                    Error::new(
                        ErrorKind::DecodeFailed,
                        format!("fund has no valid {field} address"),
                    )
                })
        };
        Ok(Self {
            address: get("vault")?,
            asset: get("asset")?,
        })
    }

    pub async fn info(&self, evm: &EvmClient) -> Result<VaultInfo> {
        let vault = IWealthVault::new(self.address, evm.provider());
        let asset = vault.getAsset().call().await.map_err(Error::from)?;
        if asset != self.asset {
            return Err(Error::new(
                ErrorKind::NetworkMismatch,
                "fund metadata asset does not match the Vault contract",
            ));
        }
        let min_deposit = vault
            .getMinDepositAmount()
            .call()
            .await
            .map_err(Error::from)?;
        let min_redeem_shares = vault
            .getMinRedeemShares()
            .call()
            .await
            .map_err(Error::from)?;
        let next_deposit_request_id = vault
            .getNextDepositRequestId()
            .call()
            .await
            .map_err(Error::from)?;
        Ok(VaultInfo {
            vault: *self,
            min_deposit,
            min_redeem_shares,
            next_deposit_request_id,
        })
    }

    pub async fn deposit_ids(&self, evm: &EvmClient, owner: Address) -> Result<Vec<U256>> {
        IWealthVault::new(self.address, evm.provider())
            .getUserDepositIds(owner)
            .call()
            .await
            .map_err(Error::from)
    }

    pub async fn share_balance(&self, evm: &EvmClient, owner: Address) -> Result<U256> {
        IWealthVault::new(self.address, evm.provider())
            .balanceOf(owner)
            .call()
            .await
            .map_err(Error::from)
    }

    pub fn direct(&self, sender: Address, action: DirectVaultAction) -> Result<ContractCall> {
        if sender.is_zero() {
            return Err(invalid("Vault sender must be a nonzero address"));
        }
        let (target, data) = match action {
            DirectVaultAction::Approve { amount } => (
                self.asset,
                IWealthAsset::approveCall {
                    spender: self.address,
                    amount,
                }
                .abi_encode(),
            ),
            DirectVaultAction::Deposit {
                assets,
                receiver,
                builder_fee,
                referral,
            } => {
                verify(receiver, Some(assets))?;
                (
                    self.address,
                    IWealthVault::requestDepositCall {
                        assets,
                        receiver,
                        builderFeeData: builder_fee,
                        referral,
                    }
                    .abi_encode(),
                )
            }
            DirectVaultAction::Redeem {
                shares,
                receiver,
                builder_fee,
                referral,
            } => {
                verify(receiver, Some(shares))?;
                (
                    self.address,
                    IWealthVault::requestRedeemCall {
                        shares,
                        receiver,
                        builderFeeData: builder_fee,
                        referral,
                    }
                    .abi_encode(),
                )
            }
            DirectVaultAction::ClaimDeposit { receiver, id } => {
                verify(receiver, None)?;
                (
                    self.address,
                    IWealthVault::claimDepositCall {
                        receiver,
                        requestId: id,
                    }
                    .abi_encode(),
                )
            }
            DirectVaultAction::ClaimRedeem { receiver, id } => {
                verify(receiver, None)?;
                (
                    self.address,
                    IWealthVault::claimRedeemCall {
                        receiver,
                        requestId: id,
                    }
                    .abi_encode(),
                )
            }
            DirectVaultAction::ClaimDelayedRedeem { receiver, id } => {
                verify(receiver, None)?;
                (
                    self.address,
                    IWealthVault::claimDelayedRedeemCall {
                        receiver,
                        requestId: id,
                    }
                    .abi_encode(),
                )
            }
        };
        Ok(ContractCall {
            from: Some(sender),
            to: target,
            data: data.into(),
            value: U256::ZERO,
        })
    }

    pub async fn relayed_deposit(
        &self,
        evm: &EvmClient,
        signer: &impl Signer,
        assets: U256,
        deadline: U256,
        referral: B256,
        permit: bool,
    ) -> Result<Bytes> {
        let owner = signer.address();
        verify(owner, Some(assets))?;
        evm.check_chain_id().await?;
        let vault = IWealthVault::new(self.address, evm.provider());
        let nonce = vault.nonces(owner).call().await.map_err(Error::from)?;
        let domain = vault.DOMAIN_SEPARATOR().call().await.map_err(Error::from)?;
        let request = sign(
            signer,
            deposit_digest(domain, owner, assets, nonce, deadline, referral),
        )
        .await?;
        let permit_signature = if permit {
            let token = IWealthAsset::new(self.asset, evm.provider());
            let nonce = token.nonces(owner).call().await.map_err(Error::from)?;
            let domain = token.DOMAIN_SEPARATOR().call().await.map_err(Error::from)?;
            sign(
                signer,
                permit_digest(domain, owner, self.address, assets, nonce, deadline),
            )
            .await?
        } else {
            Bytes::new()
        };
        Ok(IWealthVault::requestDepositOnBehalfCall {
            onBehalf: owner,
            assets,
            deadline,
            permitSignature: permit_signature,
            requestSignature: request,
            referral,
        }
        .abi_encode()
        .into())
    }

    pub async fn relayed_redeem(
        &self,
        evm: &EvmClient,
        signer: &impl Signer,
        shares: U256,
        deadline: U256,
        referral: B256,
    ) -> Result<Bytes> {
        let owner = signer.address();
        verify(owner, Some(shares))?;
        evm.check_chain_id().await?;
        let vault = IWealthVault::new(self.address, evm.provider());
        let nonce = vault.nonces(owner).call().await.map_err(Error::from)?;
        let domain = vault.DOMAIN_SEPARATOR().call().await.map_err(Error::from)?;
        let signature = sign(
            signer,
            redeem_digest(domain, owner, shares, nonce, deadline, referral),
        )
        .await?;
        Ok(IWealthVault::requestRedeemOnBehalfCall {
            onBehalf: owner,
            shares,
            deadline,
            referral,
            signature,
        }
        .abi_encode()
        .into())
    }
}

pub fn permit_digest(
    domain: B256,
    owner: Address,
    spender: Address,
    value: U256,
    nonce: U256,
    deadline: U256,
) -> B256 {
    digest(
        domain,
        Permit {
            owner,
            spender,
            value,
            nonce,
            deadline,
        }
        .eip712_hash_struct(),
    )
}

pub fn deposit_digest(
    domain: B256,
    owner: Address,
    assets: U256,
    nonce: U256,
    deadline: U256,
    referral: B256,
) -> B256 {
    digest(
        domain,
        RequestDeposit {
            owner,
            assets,
            nonce,
            deadline,
            referral,
        }
        .eip712_hash_struct(),
    )
}

pub fn redeem_digest(
    domain: B256,
    owner: Address,
    shares: U256,
    nonce: U256,
    deadline: U256,
    referral: B256,
) -> B256 {
    digest(
        domain,
        RequestRedeem {
            owner,
            shares,
            nonce,
            deadline,
            referral,
        }
        .eip712_hash_struct(),
    )
}

fn digest(domain: B256, data: B256) -> B256 {
    keccak256([&[0x19, 0x01][..], domain.as_slice(), data.as_slice()].concat())
}

async fn sign(signer: &impl Signer, hash: B256) -> Result<Bytes> {
    let signature = signer
        .sign_hash(&hash)
        .await
        .map_err(|_| Error::new(ErrorKind::SigningFailed, "cannot sign Vault action"))?;
    Ok(signature.as_bytes().to_vec().into())
}

fn verify(receiver: Address, amount: Option<U256>) -> Result<()> {
    if receiver.is_zero() || amount.is_some_and(|amount| amount.is_zero()) {
        return Err(invalid(
            "Vault action requires a nonzero receiver and positive amount",
        ));
    }
    Ok(())
}

fn invalid(message: &str) -> Error {
    Error::new(ErrorKind::InvalidInput, message)
}
