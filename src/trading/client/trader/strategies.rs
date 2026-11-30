use super::{
    DcaParams, InstrumentRef, MarketTrader, Order, OrderBuilder, OrderReceipt, OrderRef, Perpetual,
    Side, StopChanges, StopOrder, TwapParams,
};

use crate::{
    Decimal, Error, ErrorKind, Result,
    trading::{
        Submission,
        advanced::{AdvancedAction, Collateral, Leverage, Margin, StrategyCancel},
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

    pub async fn update_leverage<'a>(
        &self,
        symbol: impl Into<InstrumentRef<'a>>,
        leverage: u32,
        margin_mode: u8,
    ) -> Result<Submission> {
        let symbol_id = self.resolve(symbol).await?.symbol().id;
        self.execute(AdvancedAction::Leverage(Leverage {
            account_id: self.account_id,
            symbol_id,
            leverage,
            margin_mode,
        }))
        .await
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
}
