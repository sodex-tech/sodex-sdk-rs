use super::{
    DcaChanges, DcaParams, InstrumentRef, MarketTrader, Order, OrderBuilder, OrderReceipt,
    OrderRef, Perpetual, Side, StopChanges, StopOrder, TwapParams,
};

use crate::{
    Decimal, Error, ErrorKind, Result,
    trading::{
        Submission,
        actions::orders::batch::check_batch_size,
        advanced::{
            AdvancedAction, Collateral, Credit, DcaModification, Leverage, Margin, ModifyOrders,
            StopModification, StrategyCancel,
        },
        signing::Signer,
    },
};

#[derive(Debug)]
pub struct StrategyReceipt {
    pub order_id: u64,
    pub submission: Submission,
}

impl StrategyReceipt {
    fn from_submission(submission: Submission) -> Result<Self> {
        let order_id = submission.data["orderID"]
            .as_u64()
            .filter(|id| *id > 0)
            .ok_or_else(|| {
                Error::new(ErrorKind::SubmissionUnknown, "missing strategy order ID")
                    .with_reference(&submission.reference)
            })?;
        Ok(Self {
            order_id,
            submission,
        })
    }
}

impl<S: Signer, M> MarketTrader<'_, S, M> {
    pub async fn start_twap<'a>(
        &self,
        symbol: impl Into<InstrumentRef<'a>>,
        params: TwapParams,
    ) -> Result<StrategyReceipt> {
        let instrument = self.resolve(symbol).await?;
        StrategyReceipt::from_submission(
            self.submit(&params.prepare(self.account_id, &instrument)?)
                .await?,
        )
    }

    pub async fn start_dca<'a>(
        &self,
        symbol: impl Into<InstrumentRef<'a>>,
        params: DcaParams,
    ) -> Result<StrategyReceipt> {
        let instrument = self.resolve(symbol).await?;
        StrategyReceipt::from_submission(
            self.submit(&params.prepare(self.account_id, &instrument)?)
                .await?,
        )
    }

    /// Patch DCA orders. [`OrderReceipt::items`] has one outcome per input, in input order.
    pub async fn modify_dca_orders<'a, T: Into<InstrumentRef<'a>>>(
        &self,
        requests: impl IntoIterator<Item = (T, u64, DcaChanges)>,
    ) -> Result<OrderReceipt> {
        let mut orders = Vec::new();
        let mut targets = Vec::new();
        for (symbol, order_id, dca) in requests {
            check_batch_size(orders.len() + 1)?;
            let instrument = self.resolve(symbol).await?;
            dca.validate_instrument(&instrument)?;
            targets.push(OrderRef::Id(order_id));
            orders.push(DcaModification {
                symbol_id: instrument.symbol().id,
                order_id,
                dca,
            });
        }
        let prepared = AdvancedAction::ModifyDcas(ModifyOrders {
            account_id: self.account_id,
            orders,
        })
        .prepare(self.client.config().network(), self.market)?;
        self.submit_orders(&prepared, targets).await
    }

    pub async fn cancel_twap<'a>(
        &self,
        symbol: impl Into<InstrumentRef<'a>>,
        order_id: u64,
    ) -> Result<StrategyReceipt> {
        let symbol_id = self.resolve(symbol).await?.symbol().id;
        StrategyReceipt::from_submission(
            self.execute(AdvancedAction::CancelTwap(StrategyCancel {
                account_id: self.account_id,
                symbol_id,
                order_id,
            }))
            .await?,
        )
    }

    pub async fn cancel_dca<'a>(
        &self,
        symbol: impl Into<InstrumentRef<'a>>,
        order_id: u64,
    ) -> Result<StrategyReceipt> {
        let symbol_id = self.resolve(symbol).await?.symbol().id;
        StrategyReceipt::from_submission(
            self.execute(AdvancedAction::CancelDca(StrategyCancel {
                account_id: self.account_id,
                symbol_id,
                order_id,
            }))
            .await?,
        )
    }
}

impl<S: Signer> MarketTrader<'_, S, Perpetual> {
    pub async fn place_stop_order<'a>(
        &self,
        symbol: impl Into<InstrumentRef<'a>>,
        side: Side,
        reduce_only: bool,
        stop: StopOrder,
    ) -> Result<OrderReceipt> {
        self.place_stop_order_with_builder(symbol, side, reduce_only, stop, None)
            .await
    }

    pub async fn place_stop_order_with_builder<'a>(
        &self,
        symbol: impl Into<InstrumentRef<'a>>,
        side: Side,
        reduce_only: bool,
        stop: StopOrder,
        builder: Option<OrderBuilder>,
    ) -> Result<OrderReceipt> {
        let instrument = self.resolve(symbol).await?;
        let action = stop.prepare_stop(self.account_id, &instrument, side, reduce_only, builder)?;
        self.submit_orders(&action, vec![]).await
    }

    pub async fn place_bracket_order<'a>(
        &self,
        symbol: impl Into<InstrumentRef<'a>>,
        entry: Order,
        stops: Vec<StopOrder>,
    ) -> Result<OrderReceipt> {
        let instrument = self.resolve(symbol).await?;
        let action = entry.prepare_bracket(self.account_id, &instrument, stops)?;
        self.submit_orders(&action, vec![]).await
    }

    pub async fn modify_stop_order<'a>(
        &self,
        symbol: impl Into<InstrumentRef<'a>>,
        target: OrderRef,
        changes: StopChanges,
    ) -> Result<OrderReceipt> {
        let instrument = self.resolve(symbol).await?;
        let action = changes.prepare(self.account_id, &instrument, target.clone())?;
        self.submit_orders(&action, vec![target]).await
    }

    /// Patch stop orders. [`OrderReceipt::items`] has one outcome per input, in input order.
    /// `OrderRef::Id(7)` and `OrderRef::ClientId("7")` both have the string reference `"7"`.
    pub async fn modify_stop_orders<'a, T: Into<InstrumentRef<'a>>>(
        &self,
        requests: impl IntoIterator<Item = (T, OrderRef, StopChanges)>,
    ) -> Result<OrderReceipt> {
        let mut orders = Vec::new();
        let mut targets = Vec::new();
        for (symbol, target, stop) in requests {
            check_batch_size(orders.len() + 1)?;
            let instrument = self.resolve(symbol).await?;
            stop.validate_instrument(&instrument)?;
            targets.push(target.clone());
            orders.push(StopModification {
                symbol_id: instrument.symbol().id,
                target,
                stop,
            });
        }
        let prepared = AdvancedAction::ModifyStops(ModifyOrders {
            account_id: self.account_id,
            orders,
        })
        .prepare(self.client.config().network(), self.market)?;
        self.submit_orders(&prepared, targets).await
    }

    /// Set the leverage multiplier and margin mode (1 for isolated, 2 for cross).
    pub async fn update_leverage<'a>(
        &self,
        symbol: impl Into<InstrumentRef<'a>>,
        leverage: u32,
        margin_mode: u8,
    ) -> Result<Submission> {
        let instrument = self.resolve(symbol).await?;
        let action =
            Leverage::prepare_for_instrument(self.account_id, &instrument, leverage, margin_mode)?;
        self.submit(&action).await
    }

    pub async fn update_margin<'a>(
        &self,
        symbol: impl Into<InstrumentRef<'a>>,
        amount: Decimal,
    ) -> Result<Submission> {
        let symbol_id = self.resolve(symbol).await?.symbol().id;
        self.execute(AdvancedAction::Margin(Margin {
            account_id: self.account_id,
            symbol_id,
            amount,
        }))
        .await
    }

    pub async fn update_collateral(&self, coin_id: u64, amount: Decimal) -> Result<Submission> {
        self.execute(AdvancedAction::Collateral(Collateral {
            account_id: self.account_id,
            coin_id,
            amount,
        }))
        .await
    }

    /// Mint Perps USDC credit with a positive amount or burn it with a negative amount.
    pub async fn update_credit(&self, amount: Decimal) -> Result<Submission> {
        self.execute(AdvancedAction::Credit(Credit {
            account_id: self.account_id,
            amount,
        }))
        .await
    }
}
