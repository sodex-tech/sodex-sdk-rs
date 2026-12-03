#![allow(
    dead_code,
    reason = "Each Cargo example uses only the helpers it needs"
)]

use alloy::signers::k256::elliptic_curve::zeroize::Zeroizing;
use sodex_sdk::Market;
use std::{
    error::Error,
    str::FromStr,
    time::{SystemTime, UNIX_EPOCH},
};

#[cfg(feature = "evm")]
pub mod chain;
#[cfg(feature = "http")]
pub mod orders;
#[cfg(all(feature = "http", feature = "evm"))]
pub mod settlement;
#[cfg(feature = "http")]
pub mod trading;

pub type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

pub fn arg<T: FromStr>(args: &mut impl Iterator<Item = String>, name: &str) -> Result<T>
where
    T::Err: Error + 'static,
{
    Ok(args
        .next()
        .ok_or_else(|| format!("missing {name}; see examples/README.md"))?
        .parse()?)
}

pub fn decimal_arg(
    args: &mut impl Iterator<Item = String>,
    name: &str,
) -> Result<sodex_sdk::Decimal> {
    let raw: String = arg(args, name)?;
    sodex_sdk::Decimal::from_str_exact(raw.trim())
        .map_err(|e| format!("invalid {name}: {e}").into())
}

pub fn market(args: &mut impl Iterator<Item = String>) -> Result<Market> {
    match args.next().as_deref() {
        Some("spot") => Ok(Market::Spot),
        Some("perps") => Ok(Market::Perps),
        _ => Err("market must be spot or perps".into()),
    }
}

pub struct WriteOptions {
    pub submit: bool,
    keystore: Option<String>,
}

impl WriteOptions {
    pub fn parse(mut args: impl Iterator<Item = String>) -> Result<Self> {
        let mut options = Self {
            submit: false,
            keystore: None,
        };
        while let Some(flag) = args.next() {
            match flag.as_str() {
                "--submit" if !options.submit => options.submit = true,
                "--keystore" if options.keystore.is_none() => {
                    let name: String = arg(&mut args, "Foundry keystore name")?;
                    validate_keystore_name(&name)?;
                    options.keystore = Some(name);
                }
                _ => return Err(format!("unexpected or repeated option {flag}").into()),
            }
        }
        Ok(options)
    }

    pub fn signer(&self, variable: &str) -> Result<alloy::signers::local::PrivateKeySigner> {
        if !self.submit {
            return Err("signing requires --submit".into());
        }
        if let Some(name) = &self.keystore {
            return unlock_keystore(name);
        }
        Zeroizing::new(
            std::env::var(variable)
                .map_err(|_| format!("provide --keystore NAME or {variable}"))?,
        )
        .parse()
        .map_err(|_| format!("invalid signing key in {variable}").into())
    }

    pub fn owner(
        &self,
        owner: sodex_sdk::Address,
    ) -> Result<alloy::signers::local::PrivateKeySigner> {
        let signer = self.signer("SODEX_PRIVATE_KEY")?;
        if signer.address() != owner {
            return Err("signer must match the account owner".into());
        }
        Ok(signer)
    }
}

pub fn side(args: &mut impl Iterator<Item = String>) -> Result<sodex_sdk::trading::signing::Side> {
    use sodex_sdk::trading::signing::Side;
    match args.next().as_deref() {
        Some("buy") => Ok(Side::Buy),
        Some("sell") => Ok(Side::Sell),
        _ => Err("expected buy or sell".into()),
    }
}

pub fn millis() -> Result<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_millis()
        .try_into()?)
}

pub fn unlock_keystore(name: &str) -> Result<alloy::signers::local::PrivateKeySigner> {
    validate_keystore_name(name)?;
    let path = std::env::home_dir()
        .ok_or("missing home directory")?
        .join(".foundry/keystores")
        .join(name);
    if !path.is_file() {
        return Err(format!("keystore not found: {}", path.display()).into());
    }
    let password = Zeroizing::new(rpassword::prompt_password("Keystore password: ")?);
    alloy::signers::local::PrivateKeySigner::decrypt_keystore(path, password.as_bytes())
        .map_err(|_| "cannot decrypt keystore".into())
}

fn validate_keystore_name(name: &str) -> Result {
    if name.is_empty()
        || name.starts_with('-')
        || std::path::Path::new(name)
            .file_name()
            .and_then(|n| n.to_str())
            != Some(name)
    {
        return Err("invalid Foundry keystore name".into());
    }
    Ok(())
}
