use super::{InstrumentRef, MarketTrader, OrderRef};

use crate::{
    Address, Market, Result,
    trading::{
        HistoryQuery,
        actions::orders::validation::{invalid, validate_account},
        client::account::{LOOKUP_HISTORY_LIMIT, order_identity_matches},
        read_types::{
            AccountTrade, PerpsAccountOpenOrders, PerpsOrder, SpotAccountOpenOrders, SpotOrder,
        },
        signing::Signer,
    },
};

/// The response type follows the market selected on the trader.
#[derive(Debug)]
pub enum MarketData<S, P> {
    Spot(S),
    Perps(P),
}

pub type AccountOrder = MarketData<SpotOrder, PerpsOrder>;

impl AccountOrder {
    pub fn common(&self) -> &SpotOrder {
        match self {
            Self::Spot(order) => order,
            Self::Perps(order) => &order.spot_order,
        }
    }
}

#[derive(Debug)]
pub enum OrderLookup {
    Found(Box<AccountOrder>),
    /// Open orders and one page of history were checked; the outcome remains unresolved.
    Unconfirmed {
        symbol: String,
        history_limit: u32,
    },
}

impl<S: Signer, M> MarketTrader<'_, S, M> {
    fn scoped<'a>(&self, mut query: HistoryQuery<'a>) -> Result<HistoryQuery<'a>> {
        validate_account(self.account_id)?;
        if query.account_id.is_some_and(|id| id != self.account_id) {
            return Err(invalid("query account differs from trader account"));
        }
        query.account_id = Some(self.account_id);
        Ok(query)
    }

    pub async fn open_orders(
        &self,
        owner: Address,
        query: HistoryQuery<'_>,
    ) -> Result<MarketData<SpotAccountOpenOrders, PerpsAccountOpenOrders>> {
        let query = self.scoped(query)?;
        match self.market {
            Market::Spot => self
                .client
                .spot_open_orders(owner, &query)
                .await
                .map(MarketData::Spot),
            Market::Perps => self
                .client
                .perps_open_orders(owner, &query)
                .await
                .map(MarketData::Perps),
        }
    }

    pub async fn order_history(
        &self,
        owner: Address,
        query: HistoryQuery<'_>,
    ) -> Result<MarketData<Vec<SpotOrder>, Vec<PerpsOrder>>> {
        let query = self.scoped(query)?;
        match self.market {
            Market::Spot => self
                .client
                .spot_order_history(owner, &query)
                .await
                .map(MarketData::Spot),
            Market::Perps => self
                .client
                .perps_order_history(owner, &query)
                .await
                .map(MarketData::Perps),
        }
    }

    pub async fn trades(
        &self,
        owner: Address,
        query: HistoryQuery<'_>,
    ) -> Result<Vec<AccountTrade>> {
        self.client
            .account_trades(self.market, owner, &self.scoped(query)?)
            .await
    }

    /// Search the market's open orders, then one bounded history page.
    /// A name absent from the catalog is an input error. A stale handle can receive
    /// a Gateway rejection after delisting. Neither establishes the order's absence.
    pub async fn find_order<'a>(
        &self,
        owner: Address,
        symbol: impl Into<InstrumentRef<'a>>,
        target: &OrderRef,
    ) -> Result<OrderLookup> {
        validate_account(self.account_id)?;
        target.validate_lookup()?;
        let instrument = self.resolve(symbol).await?;
        let symbol = &instrument.symbol().name;
        let query = HistoryQuery {
            symbol: Some(symbol),
            ..Default::default()
        };

        let matches = |row: &AccountOrder| {
            let row = row.common();
            order_identity_matches(
                symbol,
                target,
                Some(&row.symbol),
                Some(row.order_id),
                Some(&row.client_order_id),
            )
        };
        let open = match self.open_orders(owner, query.clone()).await? {
            MarketData::Spot(snapshot) => snapshot
                .orders
                .into_iter()
                .map(AccountOrder::Spot)
                .find(matches),
            MarketData::Perps(snapshot) => snapshot
                .orders
                .into_iter()
                .map(AccountOrder::Perps)
                .find(matches),
        };
        if let Some(order) = open {
            return Ok(OrderLookup::Found(Box::new(order)));
        }

        let history_query = query.for_order_lookup(self.market);
        let history = match self.order_history(owner, history_query).await? {
            MarketData::Spot(rows) => rows.into_iter().map(AccountOrder::Spot).find(matches),
            MarketData::Perps(rows) => rows.into_iter().map(AccountOrder::Perps).find(matches),
        };
        Ok(match history {
            Some(order) => OrderLookup::Found(Box::new(order)),
            None => OrderLookup::Unconfirmed {
                symbol: symbol.clone(),
                history_limit: LOOKUP_HISTORY_LIMIT,
            },
        })
    }
}
