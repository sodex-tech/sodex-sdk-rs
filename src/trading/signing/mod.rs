//! Offline Trading action preparation and EIP-712 signing.

pub use super::actions::orders::{
    cancel::{CancelRequest, OrderReference},
    conditional::{PerpsBracketRequest, PerpsStopRequest, StopOrder, StopType},
    place::{OrderBuilder, OrderKind, OrderRequest, Side, TimeInForce},
};
pub use super::actions::{authorization::prepare_revoke_key, prepared::PreparedAction};

use crate::{Address, B256, Error, ErrorKind, Market, Network, Result};

pub use alloy::signers::Signer;
use alloy::{
    primitives::hex,
    sol,
    sol_types::{SolStruct, eip712_domain},
};

mod nonce;

pub use nonce::Nonce;

sol! {
    struct ExchangeAction {
        bytes32 payloadHash;
        uint64 nonce;
    }
}

pub(super) fn digest(network: Network, market: Market, payload_hash: B256, nonce: u64) -> B256 {
    let name = match market {
        Market::Spot => "spot",
        Market::Perps => "futures",
    };
    let domain = eip712_domain! {
        name: name,
        version: "1",
        chain_id: network.chain_id(),
        verifying_contract: Address::ZERO,
    };
    ExchangeAction {
        payloadHash: payload_hash,
        nonce,
    }
    .eip712_signing_hash(&domain)
}

pub(super) async fn sign(signer: &impl Signer, digest: B256) -> Result<String> {
    let signature = signer.sign_hash(&digest).await.map_err(|_| {
        Error::new(
            ErrorKind::SigningFailed,
            "signer did not sign the Trading action",
        )
    })?;
    let mut typed = [0; 66];
    typed[0] = 1;
    typed[1..].copy_from_slice(&signature.as_rsy());
    Ok(hex::encode_prefixed(typed))
}
