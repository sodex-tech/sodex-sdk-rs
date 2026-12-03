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

/// Expected EIP-712 separators for a relayed request. An asset domain requests an ERC-2612 permit.
#[derive(Debug, Clone, Copy)]
pub struct TrustedVaultDomains {
    pub vault: B256,
    pub asset: Option<B256>,
}

pub fn eip712_domain_separator(
    name: &str,
    version: &str,
    chain_id: u64,
    verifying_contract: Address,
) -> B256 {
    alloy::sol_types::eip712_domain! {
        name: name.to_owned(), version: version.to_owned(), chain_id: chain_id,
        verifying_contract: verifying_contract,
    }
    .separator()
}

fn verify_domain(local: B256, reported: B256, pinned: Option<B256>) -> Result<B256> {
    if reported.is_zero() || reported != local || pinned.is_some_and(|pin| pin != local) {
        return Err(Error::new(
            ErrorKind::SigningFailed,
            "EIP-712 domain separator mismatch",
        ));
    }
    Ok(local)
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

    pub fn domain_separator(&self, name: &str, chain_id: u64) -> B256 {
        eip712_domain_separator(name, "1", chain_id, self.address)
    }

    async fn verified_domains(
        &self,
        evm: &EvmClient,
        permit: bool,
        pins: Option<TrustedVaultDomains>,
    ) -> Result<TrustedVaultDomains> {
        let chain_id = evm.check_chain_id().await?;
        let vault = IWealthVault::new(self.address, evm.provider());
        if vault.getAsset().call().await? != self.asset {
            return Err(Error::new(
                ErrorKind::NetworkMismatch,
                "fund metadata asset does not match the Vault contract",
            ));
        }
        let domain = verify_domain(
            self.domain_separator(&vault.name().call().await?, chain_id),
            vault.DOMAIN_SEPARATOR().call().await?,
            pins.map(|p| p.vault),
        )?;
        let asset = if permit {
            let token = IWealthAsset::new(self.asset, evm.provider());
            let metadata = token.eip712Domain().call().await;
            let (name, version) = match metadata {
                Ok(d) => {
                    if d.fields.0 != [0x0f]
                        || d.chainId != U256::from(chain_id)
                        || d.verifyingContract != self.asset
                        || !d.salt.is_zero()
                        || !d.extensions.is_empty()
                    {
                        return Err(Error::new(
                            ErrorKind::SigningFailed,
                            "unexpected asset EIP-712 domain fields",
                        ));
                    }
                    (d.name, d.version)
                }
                Err(err) if unsupported_domain_method(&err) => {
                    (token.name().call().await?, "1".into())
                }
                Err(err) => return Err(err.into()),
            };
            Some(verify_domain(
                eip712_domain_separator(&name, &version, chain_id, self.asset),
                token.DOMAIN_SEPARATOR().call().await?,
                pins.and_then(|p| p.asset),
            )?)
        } else {
            None
        };
        Ok(TrustedVaultDomains {
            vault: domain,
            asset,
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
        verify(signer.address(), Some(assets))?;
        let domains = self.verified_domains(evm, permit, None).await?;
        self.sign_deposit(evm, signer, assets, deadline, referral, domains)
            .await
    }

    /// Verify caller-pinned domains. Supply an asset separator to include a permit.
    pub async fn relayed_deposit_with_domains(
        &self,
        evm: &EvmClient,
        signer: &impl Signer,
        assets: U256,
        deadline: U256,
        referral: B256,
        domains: TrustedVaultDomains,
    ) -> Result<Bytes> {
        verify(signer.address(), Some(assets))?;
        let domains = self
            .verified_domains(evm, domains.asset.is_some(), Some(domains))
            .await?;
        self.sign_deposit(evm, signer, assets, deadline, referral, domains)
            .await
    }

    async fn sign_deposit(
        &self,
        evm: &EvmClient,
        signer: &impl Signer,
        assets: U256,
        deadline: U256,
        referral: B256,
        domains: TrustedVaultDomains,
    ) -> Result<Bytes> {
        let owner = signer.address();
        let vault = IWealthVault::new(self.address, evm.provider());
        let nonce = vault.nonces(owner).call().await?;
        let permit = if let Some(domain) = domains.asset {
            let nonce = IWealthAsset::new(self.asset, evm.provider())
                .nonces(owner)
                .call()
                .await?;
            Some(permit_digest(
                domain,
                owner,
                self.address,
                assets,
                nonce,
                deadline,
            ))
        } else {
            None
        };
        let request = sign(
            signer,
            deposit_digest(domains.vault, owner, assets, nonce, deadline, referral),
        )
        .await?;
        let permit_signature = match permit {
            Some(digest) => sign(signer, digest).await?,
            None => Bytes::new(),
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
        self.sign_redeem(evm, signer, shares, deadline, referral, None)
            .await
    }

    /// Verify the vault domain against the caller’s pinned separator before signing.
    pub async fn relayed_redeem_with_domain(
        &self,
        evm: &EvmClient,
        signer: &impl Signer,
        shares: U256,
        deadline: U256,
        referral: B256,
        domain: B256,
    ) -> Result<Bytes> {
        self.sign_redeem(evm, signer, shares, deadline, referral, Some(domain))
            .await
    }

    async fn sign_redeem(
        &self,
        evm: &EvmClient,
        signer: &impl Signer,
        shares: U256,
        deadline: U256,
        referral: B256,
        domain: Option<B256>,
    ) -> Result<Bytes> {
        let owner = signer.address();
        verify(owner, Some(shares))?;
        let pins = domain.map(|vault| TrustedVaultDomains { vault, asset: None });
        let domain = self.verified_domains(evm, false, pins).await?.vault;
        let vault = IWealthVault::new(self.address, evm.provider());
        let nonce = vault.nonces(owner).call().await?;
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

// Tokens predating ERC-5267 may return empty data or revert for this selector.
fn unsupported_domain_method(err: &alloy::contract::Error) -> bool {
    use alloy::contract::Error as ContractError;
    match err {
        ContractError::ZeroData(..) => true,
        ContractError::TransportError(error) => error.as_error_resp().is_some_and(|e| {
            matches!(e.code, 3 | -32601) || e.message.contains("execution reverted")
        }),
        _ => false,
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
