use super::types::{BridgeDepositOrder, DepositRefund, SignedDepositRefund};
use crate::{Address, Error, ErrorKind, Result, trading::signing::Signer};

use alloy::primitives::{Signature, hex};

impl DepositRefund {
    /// Build from a rejected order. Supply 16 bytes from a cryptographic random source.
    pub fn from_rejected_order(
        order: &BridgeDepositOrder,
        payer: Address,
        nonce: [u8; 16],
        expiry_time: u64,
    ) -> Result<Self> {
        if order.aml_status != "Rejected" || order.sender.parse::<Address>().ok() != Some(payer) {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "refund requires a rejected order from the signing payer",
            ));
        }
        let account = payer.to_checksum(None);
        let refund = Self {
            account: account.clone(),
            chain: order.chain.clone(),
            token: order.token.clone(),
            tx_hash: order.tx_hash.clone(),
            event_index: order.event_index.clone(),
            refund_address: account,
            nonce: hex::encode(nonce),
            expiry_time: expiry_time.to_string(),
        };
        refund.validate()?;
        Ok(refund)
    }

    fn validate(&self) -> Result<Address> {
        let payer = self.account.parse::<Address>().map_err(|_| {
            Error::new(
                ErrorKind::InvalidInput,
                "invalid Mirror refund payer address",
            )
        })?;
        if self.refund_address.parse::<Address>().ok() != Some(payer) {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "Mirror refund destination must be the original payer",
            ));
        }
        // Mirror trims these fields when rebuilding the signed message.
        if self.chain.is_empty()
            || self.token.is_empty()
            || self.tx_hash.is_empty()
            || [&self.chain, &self.token, &self.tx_hash, &self.event_index]
                .into_iter()
                .any(|field| field.trim() != field || field.contains(['\r', '\n']))
        {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "refund fields must be single-line strings without surrounding whitespace and include a chain, token and transaction hash",
            ));
        }
        if self.nonce.len() != 32
            || !self
                .nonce
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "refund nonce must be 32 lowercase hex digits",
            ));
        }
        parse_expiry(&self.expiry_time)?;
        Ok(payer)
    }

    /// Exact UTF-8 text for an EIP-191 personal signature, with no trailing newline.
    pub fn signing_message(&self) -> Result<String> {
        self.validate()?;
        Ok(self.render_signing_message())
    }

    fn render_signing_message(&self) -> String {
        // Mirror signs the upstream names n and to even though Gateway takes camelCase keys.
        format!(
            "SoSoValue Custody Refund v2\naudience: sodex-mirror-server:prod\naccount: {}\nchain: {}\ntoken: {}\ntxHash: {}\nn: {}\nto: {}\nnonce: {}\nexpiryTime: {}",
            self.account,
            self.chain,
            self.token,
            self.tx_hash,
            self.event_index,
            self.refund_address,
            self.nonce,
            self.expiry_time
        )
    }

    /// Sign this refund with the original payer's signer without submitting it.
    pub async fn sign(&self, signer: &(impl Signer + Sync)) -> Result<SignedDepositRefund> {
        if self.validate()? != signer.address() {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "Mirror refund payer differs from signing address",
            ));
        }
        let message = self.render_signing_message();
        let signature = signer
            .sign_message(message.as_bytes())
            .await
            .map_err(|_| Error::new(ErrorKind::SigningFailed, "cannot sign Mirror refund"))?;
        Ok(SignedDepositRefund {
            refund: self.clone(),
            account_sign: signature.to_string(),
        })
    }
}

fn parse_expiry(value: &str) -> Result<u64> {
    value
        .parse::<u64>()
        .ok()
        .filter(|expiry| *expiry > 0 && *expiry <= i64::MAX as u64 && expiry.to_string() == value)
        .ok_or_else(|| {
            Error::new(
                ErrorKind::InvalidInput,
                "refund expiryTime must be canonical decimal Unix seconds",
            )
        })
}

impl SignedDepositRefund {
    /// Validate the unsigned refund fields and the EIP-191 signature format.
    pub fn validate(&self) -> Result<()> {
        self.refund.validate()?;
        // Mirror only normalizes the two raw and two legacy recovery bytes.
        let valid = self
            .account_sign
            .strip_prefix("0x")
            .filter(|encoded| encoded.len() == 130)
            .and_then(|encoded| hex::decode(encoded).ok())
            .is_some_and(|bytes| {
                bytes.len() == 65
                    && matches!(bytes[64], 0 | 1 | 27 | 28)
                    && Signature::from_raw(&bytes)
                        .is_ok_and(|sig| !sig.r().is_zero() && !sig.s().is_zero())
            });
        if !valid {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "refund accountSign must be a 0x-prefixed, 65-byte signature with recovery byte 0, 1, 27 or 28",
            ));
        }
        Ok(())
    }
}
