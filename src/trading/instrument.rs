use super::types::Symbol;

use crate::{Market, Network};

use std::sync::Arc;

/// Metadata snapshot from one trading endpoint. Reuse it to avoid further metadata reads.
#[derive(Debug, Clone)]
pub struct Instrument {
    pub(in crate::trading) symbol: Arc<Symbol>,
    pub(in crate::trading) network: Network,
    pub(in crate::trading) endpoint: url::Url,
    pub(in crate::trading) market: Market,
}

impl Instrument {
    pub fn symbol(&self) -> &Symbol {
        &self.symbol
    }

    pub fn market(&self) -> Market {
        self.market
    }

    pub fn network(&self) -> Network {
        self.network
    }
}

pub enum InstrumentRef<'a> {
    Name(&'a str),
    Resolved(&'a Instrument),
}

impl<'a> From<&'a str> for InstrumentRef<'a> {
    fn from(name: &'a str) -> Self {
        Self::Name(name)
    }
}

impl<'a> From<&'a String> for InstrumentRef<'a> {
    fn from(name: &'a String) -> Self {
        Self::Name(name)
    }
}

impl<'a> From<&'a Instrument> for InstrumentRef<'a> {
    fn from(instrument: &'a Instrument) -> Self {
        Self::Resolved(instrument)
    }
}
