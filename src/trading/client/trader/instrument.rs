use super::{Instrument, InstrumentRef, invalid};

use crate::{
    Market, Result,
    trading::{TradingClient, types::Symbol},
};

use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
};
use tokio::sync::OnceCell;

type ColdLoad = Arc<OnceCell<Result<Arc<Catalog>>>>;

struct Catalog {
    generation: u64,
    symbols: HashMap<String, Arc<Symbol>>,
}

#[derive(Clone, Default)]
pub(crate) struct InstrumentCache {
    spot: Arc<RwLock<MarketCache>>,
    perps: Arc<RwLock<MarketCache>>,
}

#[derive(Default)]
struct MarketCache {
    snapshot: Option<Arc<Catalog>>,
    cold_load: Option<ColdLoad>,
    generation: u64,
}

impl TradingClient {
    async fn catalog(&self, market: Market, refresh: bool) -> Result<Arc<Catalog>> {
        let cache = match market {
            Market::Spot => &self.instruments.spot,
            Market::Perps => &self.instruments.perps,
        };
        let current = cache
            .read()
            .expect("catalog lock poisoned")
            .snapshot
            .clone();
        if let Some(snapshot) = current {
            if refresh {
                return self.load_catalog(market, cache).await;
            }
            return Ok(snapshot);
        }

        let load = {
            let mut state = cache.write().expect("catalog lock poisoned");
            if let Some(snapshot) = &state.snapshot {
                return Ok(snapshot.clone());
            }
            state
                .cold_load
                .get_or_insert_with(ColdLoad::default)
                .clone()
        };
        load.get_or_init(|| async {
            let result = self.load_catalog(market, cache).await;
            cache.write().expect("catalog lock poisoned").cold_load = None;
            result
        })
        .await
        .clone()
    }

    async fn load_catalog(
        &self,
        market: Market,
        cache: &RwLock<MarketCache>,
    ) -> Result<Arc<Catalog>> {
        let generation = {
            let mut state = cache.write().expect("catalog lock poisoned");
            state.generation = state
                .generation
                .checked_add(1)
                .ok_or_else(|| invalid("instrument catalog generation exhausted"))?;
            state.generation
        };
        let symbols = self
            .symbols(market)
            .await?
            .into_iter()
            .map(|s| (s.name.to_ascii_lowercase(), Arc::new(s)))
            .collect();
        let next = Arc::new(Catalog {
            generation,
            symbols,
        });
        let mut current = cache.write().expect("catalog lock poisoned");
        if let Some(newer) = current
            .snapshot
            .as_ref()
            .filter(|c| c.generation > generation)
        {
            return Ok(newer.clone());
        }
        let previous = current.snapshot.replace(next.clone());
        drop(current);
        drop(previous);
        Ok(next)
    }

    /// Replace the shared market catalog. Existing instrument handles remain snapshots.
    pub async fn refresh_instruments(&self, market: Market) -> Result<()> {
        self.catalog(market, true).await?;
        Ok(())
    }

    pub async fn instrument(&self, market: Market, name: &str) -> Result<Instrument> {
        let catalog = self.catalog(market, false).await?;
        let symbol = catalog
            .symbols
            .get(&name.to_ascii_lowercase())
            .ok_or_else(|| invalid(format!("unknown {} symbol {name}", market.name())))?;
        Ok(Instrument {
            symbol: symbol.clone(),
            market,
            network: self.config().network(),
            endpoint: self.config().trading(market),
        })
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
