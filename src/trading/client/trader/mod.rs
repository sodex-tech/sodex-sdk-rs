//! Account-bound order entry. Instrument catalogs are shared by clones of a client.

pub use crate::trading::actions::orders::entry::{Order, Replace, StopChanges};
pub use crate::trading::actions::{DcaParams, TwapParams};
use crate::trading::actions::{
    kind::ActionKind,
    orders::{batch::check_batch_size, validation::invalid},
};
pub use crate::trading::instrument::{Instrument, InstrumentRef};
pub use crate::trading::signing::{
    OrderBuilder, OrderReference as OrderRef, Side, StopOrder, StopType, TimeInForce,
};
use crate::{
    Market, Result,
    trading::{
        Submission, TradingClient,
        advanced::{AdvancedAction, ReplaceOrders, ScheduleCancel, prepare_batch},
        signing::{CancelRequest, PreparedAction, Signer},
    },
};

use std::marker::PhantomData;

mod instrument;
mod reads;
mod receipt;
mod strategies;

pub(crate) use instrument::InstrumentCache;
pub use reads::{AccountOrder, MarketData, OrderLookup};
pub use receipt::{OrderOutcome, OrderReceipt, OrderStatus};
pub use strategies::StrategyReceipt;

/// A borrowed account and signing identity. The signer can be a hardware or remote signer.
pub struct Trader<'a, S> {
    client: &'a TradingClient,
    account_id: u64,
    signer: &'a S,
    api_key: Option<&'a str>,
}

/// Marker for methods exclusive to the perpetual futures market.
pub struct Perpetual;

/// Order entry and scoped reads for one trading account and market.
pub struct MarketTrader<'a, S, M = ()> {
    client: &'a TradingClient,
    account_id: u64,
    signer: &'a S,
    api_key: Option<&'a str>,
    market: Market,
    marker: PhantomData<M>,
}

impl TradingClient {
    pub fn trader<'a, S: Signer>(&'a self, account_id: u64, signer: &'a S) -> Trader<'a, S> {
        Trader {
            client: self,
            account_id,
            signer,
            api_key: None,
        }
    }

    pub fn trader_with_api_key<'a, S: Signer>(
        &'a self,
        account_id: u64,
        signer: &'a S,
        key_name: &'a str,
    ) -> Trader<'a, S> {
        Trader {
            api_key: Some(key_name),
            ..self.trader(account_id, signer)
        }
    }
}

impl<'a, S: Signer> Trader<'a, S> {
    fn bind<M>(&self, market: Market) -> MarketTrader<'a, S, M> {
        MarketTrader {
            client: self.client,
            account_id: self.account_id,
            signer: self.signer,
            api_key: self.api_key,
            market,
            marker: PhantomData,
        }
    }

    pub fn spot(&self) -> MarketTrader<'a, S> {
        self.bind(Market::Spot)
    }

    pub fn perps(&self) -> MarketTrader<'a, S, Perpetual> {
        self.bind(Market::Perps)
    }

    /// Shared operations for callers choosing the market at runtime.
    pub fn market(&self, market: Market) -> MarketTrader<'a, S> {
        self.bind(market)
    }
}

impl<S: Signer, M> MarketTrader<'_, S, M> {
    pub async fn instrument(&self, name: &str) -> Result<Instrument> {
        self.client.instrument(self.market, name).await
    }

    async fn resolve<'a>(&self, input: impl Into<InstrumentRef<'a>>) -> Result<Instrument> {
        self.client.resolve_instrument(self.market, input).await
    }

    async fn submit(&self, action: &PreparedAction) -> Result<Submission> {
        self.client.submit(action, self.signer, self.api_key).await
    }

    async fn submit_orders(
        &self,
        action: &PreparedAction,
        targets: Vec<OrderRef>,
    ) -> Result<OrderReceipt> {
        // Use the IDs from the signed action, including Spot's separate cancel request IDs.
        let references = action.batch().map_or_else(
            || {
                vec![
                    action
                        .spot_cancel_id()
                        .unwrap_or(action.reference())
                        .to_owned(),
                ]
            },
            <[String]>::to_vec,
        );
        let submission = self.submit(action).await.map_err(|error| {
            if error.kind != crate::ErrorKind::SubmissionUnknown {
                return error;
            }
            match action.kind() {
                ActionKind::ReplaceOrder => error.with_reference(references.join(",")),
                ActionKind::BatchCancelOrder => error.with_reference(
                    targets
                        .iter()
                        .map(OrderRef::value)
                        .collect::<Vec<_>>()
                        .join(","),
                ),
                _ => error,
            }
        })?;
        Ok(OrderReceipt::new(
            submission,
            references,
            targets,
            action.kind(),
        ))
    }

    async fn execute(&self, action: AdvancedAction) -> Result<Submission> {
        self.submit(&action.prepare(self.client.config().network(), self.market)?)
            .await
    }

    pub async fn prepare_order<'a>(
        &self,
        symbol: impl Into<InstrumentRef<'a>>,
        order: &Order,
    ) -> Result<PreparedAction> {
        order.prepare(self.account_id, &self.resolve(symbol).await?)
    }

    pub async fn place_order<'a>(
        &self,
        symbol: impl Into<InstrumentRef<'a>>,
        order: Order,
    ) -> Result<OrderReceipt> {
        let prepared = self.prepare_order(symbol, &order).await?;
        self.submit_orders(&prepared, vec![]).await
    }

    pub async fn place_orders<'a, T: Into<InstrumentRef<'a>>>(
        &self,
        orders: impl IntoIterator<Item = (T, Order)>,
    ) -> Result<OrderReceipt> {
        let mut actions = Vec::new();
        for (symbol, order) in orders {
            check_batch_size(actions.len() + 1)?;
            actions.push(self.prepare_order(symbol, &order).await?);
        }
        self.submit_orders(&prepare_batch(&actions)?, vec![]).await
    }

    async fn prepare_cancel<'a>(
        &self,
        symbol: impl Into<InstrumentRef<'a>>,
        target: &OrderRef,
        cancel_id: Option<String>,
    ) -> Result<PreparedAction> {
        let instrument = self.resolve(symbol).await?;
        let id = match self.market {
            Market::Spot => {
                Some(cancel_id.unwrap_or_else(crate::trading::actions::orders::entry::new_id))
            }
            Market::Perps if cancel_id.is_some() => {
                return Err(invalid("cancel request IDs apply to Spot"));
            }
            Market::Perps => None,
        };
        CancelRequest {
            account_id: self.account_id,
            target: target.clone(),
            cancel_id: id,
        }
        .prepare(instrument.network(), self.market, instrument.symbol())
    }

    pub async fn cancel_order<'a>(
        &self,
        symbol: impl Into<InstrumentRef<'a>>,
        target: OrderRef,
    ) -> Result<OrderReceipt> {
        self.cancel_order_with_id(symbol, target, None).await
    }

    pub async fn cancel_order_with_id<'a>(
        &self,
        symbol: impl Into<InstrumentRef<'a>>,
        target: OrderRef,
        cancel_id: Option<String>,
    ) -> Result<OrderReceipt> {
        let action = self.prepare_cancel(symbol, &target, cancel_id).await?;
        self.submit_orders(&action, vec![target]).await
    }

    pub async fn cancel_orders<'a, T: Into<InstrumentRef<'a>>>(
        &self,
        orders: impl IntoIterator<Item = (T, OrderRef)>,
    ) -> Result<OrderReceipt> {
        self.cancel_orders_with_ids(
            orders
                .into_iter()
                .map(|(symbol, target)| (symbol, target, None)),
        )
        .await
    }

    /// Supply a distinct request ID for each Spot cancellation, or allow automatic IDs.
    pub async fn cancel_orders_with_ids<'a, T: Into<InstrumentRef<'a>>>(
        &self,
        orders: impl IntoIterator<Item = (T, OrderRef, Option<String>)>,
    ) -> Result<OrderReceipt> {
        let mut actions = Vec::new();
        let mut targets = Vec::new();
        for (symbol, target, cancel_id) in orders {
            check_batch_size(actions.len() + 1)?;
            let action = self.prepare_cancel(symbol, &target, cancel_id).await?;
            actions.push(action);
            targets.push(target);
        }
        self.submit_orders(&prepare_batch(&actions)?, targets).await
    }

    pub async fn replace_order<'a>(
        &self,
        symbol: impl Into<InstrumentRef<'a>>,
        target: OrderRef,
        changes: Replace,
    ) -> Result<OrderReceipt> {
        self.replace_orders([(symbol, target, changes)]).await
    }

    pub async fn replace_orders<'a, T: Into<InstrumentRef<'a>>>(
        &self,
        requests: impl IntoIterator<Item = (T, OrderRef, Replace)>,
    ) -> Result<OrderReceipt> {
        let mut orders = Vec::new();
        let mut targets = Vec::new();
        for (symbol, target, changes) in requests {
            check_batch_size(orders.len() + 1)?;
            let instrument = self.resolve(symbol).await?;
            targets.push(target.clone());
            orders.push(changes.replacement(&instrument, target)?);
        }
        let prepared = AdvancedAction::Replace(ReplaceOrders {
            account_id: self.account_id,
            orders,
        })
        .prepare(self.client.config().network(), self.market)?;
        self.submit_orders(&prepared, targets).await
    }

    async fn schedule(&self, time: Option<u64>) -> Result<Submission> {
        self.execute(AdvancedAction::ScheduleCancel(ScheduleCancel {
            account_id: self.account_id,
            scheduled_timestamp: time,
        }))
        .await
    }

    pub async fn schedule_cancel_at(&self, timestamp_ms: u64) -> Result<Submission> {
        self.schedule(Some(timestamp_ms)).await
    }

    pub async fn clear_scheduled_cancel(&self) -> Result<Submission> {
        self.schedule(None).await
    }
}

impl<S: Signer> Trader<'_, S> {
    /// Transfer with the bound account as source.
    pub async fn transfer(
        &self,
        id: u64,
        coin: crate::trading::transfer::TransferCoin,
        amount: crate::Decimal,
        route: crate::trading::transfer::TransferRoute,
    ) -> Result<Submission> {
        let action = crate::trading::transfer::Transfer {
            id,
            coin,
            amount,
            route,
            from_account_id: self.account_id,
        }
        .prepare(self.client.config().network())?;
        self.client.submit(&action, self.signer, self.api_key).await
    }

    pub async fn revoke_api_key(&self, market: Market, name: &str) -> Result<Submission> {
        let action = crate::trading::signing::prepare_revoke_key(
            self.client.config().network(),
            market,
            self.account_id,
            name,
        )?;
        self.client.submit(&action, self.signer, self.api_key).await
    }
}
