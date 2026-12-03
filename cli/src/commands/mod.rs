use sodex_sdk::{Error, ErrorKind, Result};
use std::path::Path;

pub mod account;
pub mod check;
pub mod evm;
pub mod market;
pub mod mirror;
pub mod orders;
pub mod relayer;
pub mod rewards;
pub mod strategies;
pub mod transfer;
pub mod wallet;
pub mod wealth;

#[derive(Clone)]
pub struct QueryPair(String, String);

impl std::str::FromStr for QueryPair {
    type Err = &'static str;

    fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
        match value.split_once('=') {
            Some((key, value)) if !key.is_empty() => Ok(Self(key.to_owned(), value.to_owned())),
            _ => Err("a query parameter must use KEY=VALUE"),
        }
    }
}

fn query(pairs: &[QueryPair]) -> Vec<(&str, &str)> {
    pairs
        .iter()
        .map(|pair| (pair.0.as_str(), pair.1.as_str()))
        .collect()
}

pub(crate) fn load<T: serde::de::DeserializeOwned>(file: &Path) -> Result<T> {
    let json =
        std::fs::read(file).map_err(|e| invalid(format!("cannot read request file: {e}")))?;
    serde_json::from_slice(&json).map_err(|e| invalid(format!("invalid request JSON: {e}")))
}

fn parse_strict_decimal(s: &str) -> std::result::Result<sodex_sdk::Decimal, String> {
    sodex_sdk::Decimal::from_str_exact(s.trim()).map_err(|e| format!("invalid exact decimal: {e}"))
}

fn invalid(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidInput, message)
}

macro_rules! map_variants {
    ($source:ty, $target:ty, $($variant:ident),+ $(,)?) => {
        impl From<$source> for $target {
            fn from(value: $source) -> Self {
                match value { $(<$source>::$variant => Self::$variant),+ }
            }
        }
    };
}

pub(super) use map_variants;
