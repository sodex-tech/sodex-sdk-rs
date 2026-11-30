use super::validation::{invalid, validate_price, validate_quantity};

use crate::{
    Decimal, Market, Result,
    trading::{
        advanced::{AdvancedAction, ModifyStop, ReplaceOrders, Replacement},
        instrument::Instrument,
        signing::{
            OrderBuilder, OrderKind, OrderReference, OrderRequest, PerpsBracketRequest,
            PerpsStopRequest, PreparedAction, Side, StopOrder, StopType, TimeInForce,
        },
    },
};

pub(in crate::trading) fn new_id() -> String {
    uuid::Uuid::new_v4().to_simple().to_string()
}

/// A single logical order. Cloning preserves its client ID.
#[derive(Clone, Debug)]
pub struct Order {
    pub client_order_id: String,
    pub side: Side,
    pub kind: OrderKind,
    pub reduce_only: bool,
    pub builder: Option<OrderBuilder>,
}

impl Order {
    pub fn new(side: Side, kind: OrderKind) -> Self {
        Self {
            client_order_id: new_id(),
            side,
            kind,
            reduce_only: false,
            builder: None,
        }
    }

    pub fn limit(side: Side, price: Decimal, quantity: Decimal) -> Self {
        Self::limit_with_tif(side, price, quantity, TimeInForce::Gtc)
    }

    pub fn limit_with_tif(
        side: Side,
        price: Decimal,
        quantity: Decimal,
        time_in_force: TimeInForce,
    ) -> Self {
        Self::new(
            side,
            OrderKind::Limit {
                price,
                quantity,
                time_in_force,
            },
        )
    }

    pub fn post_only(side: Side, price: Decimal, quantity: Decimal) -> Self {
        Self::limit_with_tif(side, price, quantity, TimeInForce::PostOnly)
    }

    pub fn ioc(side: Side, price: Decimal, quantity: Decimal) -> Self {
        Self::limit_with_tif(side, price, quantity, TimeInForce::Ioc)
    }

    pub fn market_quantity(side: Side, quantity: Decimal) -> Self {
        Self::new(side, OrderKind::MarketQuantity { quantity })
    }

    pub fn market_funds(side: Side, funds: Decimal) -> Self {
        Self::new(side, OrderKind::MarketFunds { funds })
    }

    pub fn client_id(mut self, id: impl Into<String>) -> Self {
        self.client_order_id = id.into();
        self
    }

    pub fn reduce_only(mut self) -> Self {
        self.reduce_only = true;
        self
    }

    pub fn with_builder(mut self, builder: OrderBuilder) -> Self {
        self.builder = Some(builder);
        self
    }

    /// Prepare a preview without loading a signer or reserving a nonce.
    pub fn prepare(&self, account_id: u64, instrument: &Instrument) -> Result<PreparedAction> {
        let request = self.request(account_id);
        let symbol = instrument.symbol();
        match self.builder {
            Some(builder) => request.prepare_with_builder(
                instrument.network(),
                instrument.market(),
                symbol,
                builder,
            ),
            None => request.prepare(instrument.network(), instrument.market(), symbol),
        }
    }

    pub fn prepare_bracket(
        &self,
        account_id: u64,
        instrument: &Instrument,
        stops: Vec<StopOrder>,
    ) -> Result<PreparedAction> {
        if instrument.market() != Market::Perps {
            return Err(invalid("bracket orders require Perps"));
        }
        let entry = self.request(account_id);
        PerpsBracketRequest { entry, stops }.prepare_with_attribution(
            instrument.network(),
            instrument.symbol(),
            self.builder,
        )
    }

    fn request(&self, account_id: u64) -> OrderRequest {
        OrderRequest {
            account_id,
            client_order_id: self.client_order_id.clone(),
            side: self.side,
            order: self.kind,
            reduce_only: self.reduce_only,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Replace {
    pub client_order_id: String,
    pub price: Option<Decimal>,
    pub quantity: Option<Decimal>,
}

impl Replace {
    pub fn price(price: Decimal) -> Self {
        Self {
            client_order_id: new_id(),
            price: Some(price),
            quantity: None,
        }
    }

    pub fn quantity(quantity: Decimal) -> Self {
        Self {
            client_order_id: new_id(),
            price: None,
            quantity: Some(quantity),
        }
    }

    pub fn with_quantity(mut self, quantity: Decimal) -> Self {
        self.quantity = Some(quantity);
        self
    }

    pub fn client_id(mut self, id: impl Into<String>) -> Self {
        self.client_order_id = id.into();
        self
    }

    pub fn prepare(
        &self,
        account_id: u64,
        instrument: &Instrument,
        target: OrderReference,
    ) -> Result<PreparedAction> {
        let order = self.clone().replacement(instrument, target)?;
        AdvancedAction::Replace(ReplaceOrders {
            account_id,
            orders: vec![order],
        })
        .prepare(instrument.network(), instrument.market())
    }

    pub(in crate::trading) fn replacement(
        self,
        instrument: &Instrument,
        target: OrderReference,
    ) -> Result<Replacement> {
        let rules = instrument.symbol().into();
        if let Some(price) = self.price {
            validate_price(price, &rules, "replacement price")?;
        }
        if let Some(quantity) = self.quantity {
            validate_quantity(quantity, &rules, false)?;
        }
        let symbol_id = instrument.symbol().id;
        let (orig_order_id, orig_cl_ord_id) = target.parts();
        Ok(Replacement {
            symbol_id,
            orig_order_id,
            orig_cl_ord_id,
            cl_ord_id: self.client_order_id,
            price: self.price,
            quantity: self.quantity,
        })
    }
}

impl StopOrder {
    /// Trigger a market order when the mark price reaches the stop price.
    pub fn market(stop_type: StopType, stop_price: Decimal) -> Self {
        Self {
            client_order_id: new_id(),
            stop_type,
            stop_price,
            limit_price: None,
            quantity: None,
        }
    }

    pub fn limit(stop_type: StopType, stop_price: Decimal, limit_price: Decimal) -> Self {
        Self {
            limit_price: Some(limit_price),
            ..Self::market(stop_type, stop_price)
        }
    }

    pub fn client_id(mut self, id: impl Into<String>) -> Self {
        self.client_order_id = id.into();
        self
    }

    pub fn quantity(mut self, quantity: Decimal) -> Self {
        self.quantity = Some(quantity);
        self
    }

    pub fn prepare_stop(
        &self,
        account_id: u64,
        instrument: &Instrument,
        side: Side,
        reduce_only: bool,
        builder: Option<OrderBuilder>,
    ) -> Result<PreparedAction> {
        if instrument.market() != Market::Perps {
            return Err(invalid("stop orders require Perps"));
        }
        PerpsStopRequest {
            account_id,
            side,
            reduce_only,
            stop: self.clone(),
        }
        .prepare_with_attribution(instrument.network(), instrument.symbol(), builder)
    }
}

#[derive(Default)]
pub struct StopChanges {
    pub price: Option<Decimal>,
    pub quantity: Option<Decimal>,
    pub stop_price: Option<Decimal>,
}

impl StopChanges {
    pub fn prepare(
        &self,
        account_id: u64,
        instrument: &Instrument,
        target: OrderReference,
    ) -> Result<PreparedAction> {
        if instrument.market() != Market::Perps {
            return Err(invalid("stop orders require Perps"));
        }
        let rules = instrument.symbol().into();
        if let Some(price) = self.price {
            validate_price(price, &rules, "limit price")?;
        }
        if let Some(stop) = self.stop_price {
            validate_price(stop, &rules, "stop price")?;
        }
        if let Some(qty) = self.quantity {
            validate_quantity(qty, &rules, false)?;
        }
        let symbol_id = instrument.symbol().id;
        let (order_id, cl_ord_id) = target.parts();
        AdvancedAction::ModifyStop(ModifyStop {
            account_id,
            symbol_id,
            order_id,
            cl_ord_id,
            price: self.price,
            quantity: self.quantity,
            stop_price: self.stop_price,
        })
        .prepare(instrument.network(), instrument.market())
    }
}
