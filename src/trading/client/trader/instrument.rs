use super::{Instrument, InstrumentRef, invalid};

use crate::{
    Market, Result,
    trading::{TradingClient, types::Symbol},
};

use std::{collections::HashMap, sync::Arc};
use tokio::sync::RwLock;

type Catalog = HashMap<String, Arc<Symbol>>;

#[derive(Clone, Default)]
pub(crate) struct InstrumentCache {
    spot: Arc<RwLock<Option<Catalog>>>,
    perps: Arc<RwLock<Option<Catalog>>>,
}

impl TradingClient {
    fn catalog(&self, market: Market) -> &RwLock<Option<Catalog>> {
        match market {
            Market::Spot => &self.instruments.spot,
            Market::Perps => &self.instruments.perps,
        }
    }

    async fn load_catalog(&self, market: Market) -> Result<Catalog> {
        Ok(self
            .symbols(market)
            .await?
            .into_iter()
            .map(|s| (s.name.to_ascii_lowercase(), Arc::new(s)))
            .collect())
    }

    /// Replace the shared market catalog. Existing instrument handles remain snapshots.
    pub async fn refresh_instruments(&self, market: Market) -> Result<()> {
        let mut catalog = self.catalog(market).write().await;
        *catalog = Some(self.load_catalog(market).await?);
        Ok(())
    }

    pub async fn instrument(&self, market: Market, name: &str) -> Result<Instrument> {
        let key = name.to_ascii_lowercase();
        let lookup = |catalog: &Catalog| -> Result<Instrument> {
            let symbol = catalog
                .get(&key)
                .ok_or_else(|| invalid(format!("unknown {} symbol {name}", market.name())))?;
            Ok(Instrument {
                symbol: symbol.clone(),
                market,
                network: self.config().network(),
                endpoint: self.config().trading(market),
            })
        };
        let cache = self.catalog(market);
        if let Some(catalog) = cache.read().await.as_ref() {
            return lookup(catalog);
        }
        let mut guard = cache.write().await;
        if let Some(catalog) = guard.as_ref() {
            return lookup(catalog);
        }
        lookup(guard.insert(self.load_catalog(market).await?))
    }

    pub(super) async fn resolve_instrument<'a>(
        &self,
        market: Market,
        input: impl Into<InstrumentRef<'a>>,
    ) -> Result<Instrument> {
        match input.into() {
            InstrumentRef::Name(name) => self.instrument(market, name).await,
            InstrumentRef::Resolved(i)
                if i.market == market
                    && i.network == self.config().network()
                    && i.endpoint == self.config().trading(market) =>
            {
                Ok(i.clone())
            }
            InstrumentRef::Resolved(_) => Err(invalid(
                "instrument belongs to another market, network or endpoint",
            )),
        }
    }
}
