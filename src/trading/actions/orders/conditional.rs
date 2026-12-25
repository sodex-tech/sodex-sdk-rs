use super::{
    place::{
        OrderBuilder, OrderKind, OrderRequest, OrderValues, PerpsOrderItem, Side, TimeInForce,
        perps_order,
    },
    validation::{
        invalid, limit_notional, validate_account, validate_active, validate_identifier,
        validate_price, validate_quantity,
    },
};

use crate::trading::{actions::prepared::PreparedAction, models::rest::market::OrderRules};
use crate::{Decimal, Market, Network, Result};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum StopType {
    StopLoss = 1,
    TakeProfit = 2,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StopOrder {
    pub client_order_id: String,
    pub stop_type: StopType,
    #[serde(deserialize_with = "crate::trading::actions::exact_decimal")]
    pub stop_price: Decimal,
    /// Omit for market execution when triggered.
    #[serde(
        default,
        deserialize_with = "crate::trading::actions::opt_decimal::deserialize"
    )]
    pub limit_price: Option<Decimal>,
    /// An attached stop defaults to the entry quantity. An independent reduce-only stop can use the full position size.
    #[serde(
        default,
        deserialize_with = "crate::trading::actions::opt_decimal::deserialize"
    )]
    pub quantity: Option<Decimal>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PerpsStopRequest {
    pub account_id: u64,
    pub side: Side,
    pub reduce_only: bool,
    pub stop: StopOrder,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PerpsBracketRequest {
    pub entry: OrderRequest,
    pub stops: Vec<StopOrder>,
}

impl StopOrder {
    fn item(
        &self,
        side: Side,
        reduce_only: bool,
        modifier: u8,
        symbol: &OrderRules<'_>,
        entry_quantity: Option<Decimal>,
    ) -> Result<(PerpsOrderItem, Value)> {
        validate_identifier(&self.client_order_id)?;
        validate_active(symbol)?;
        validate_price(self.stop_price, symbol, "stop price")?;
        let (kind, tif) = if let Some(price) = self.limit_price {
            validate_price(price, symbol, "limit price")?;
            (1, TimeInForce::Gtc)
        } else {
            (2, TimeInForce::Ioc)
        };
        let quantity = self.quantity.or(entry_quantity);
        if let Some(quantity) = quantity {
            validate_quantity(quantity, symbol, self.limit_price.is_none())?;
            if let Some(price) = self.limit_price {
                limit_notional(price, quantity, symbol, reduce_only)?;
            }
        } else if modifier == 4 || !reduce_only {
            return Err(invalid("stop requires a quantity"));
        }
        let wire = PerpsOrderItem {
            client_id: self.client_order_id.clone(),
            modifier,
            values: OrderValues {
                side: side as u8,
                kind,
                time_in_force: tif as u8,
                price: self.limit_price.map(|n| n.normalize().to_string()),
                quantity: quantity.map(|n| n.normalize().to_string()),
                funds: None,
            },
            stop: Some(StopValues {
                stop_price: self.stop_price.normalize().to_string(),
                stop_type: self.stop_type as u8,
                trigger_type: 2,
            }),
            reduce_only,
            position_side: 1,
        };
        let preview = json!({"client_order_id":self.client_order_id,"side":side,"stop_type":self.stop_type,
            "trigger_type":"mark_price","stop_price":self.stop_price,"limit_price":self.limit_price,
            "quantity":quantity,"quantity_unit":symbol.base_coin,"quote_unit":symbol.quote_coin,"reduce_only":reduce_only});
        Ok((wire, preview))
    }
}

impl PerpsStopRequest {
    pub fn prepare<'a>(
        &self,
        network: Network,
        symbol: impl Into<OrderRules<'a>>,
    ) -> Result<PreparedAction> {
        self.prepare_with_attribution(network, symbol, None)
    }

    pub(in crate::trading) fn prepare_with_attribution<'a>(
        &self,
        network: Network,
        symbol: impl Into<OrderRules<'a>>,
        builder: Option<OrderBuilder>,
    ) -> Result<PreparedAction> {
        let symbol = &symbol.into();
        symbol.check_market(Market::Perps)?;
        validate_account(self.account_id)?;
        let (item, mut preview) = self
            .stop
            .item(self.side, self.reduce_only, 2, symbol, None)?;
        preview["account_id"] = json!(self.account_id);
        preview["symbol_id"] = json!(symbol.id);
        preview["symbol"] = json!(symbol.name);
        perps_order(
            network,
            self.account_id,
            symbol,
            vec![item],
            builder,
            preview,
            self.stop.client_order_id.clone(),
        )
    }
}

impl PerpsBracketRequest {
    pub fn prepare<'a>(
        &self,
        network: Network,
        symbol: impl Into<OrderRules<'a>>,
    ) -> Result<PreparedAction> {
        self.prepare_with_attribution(network, symbol, None)
    }

    pub(in crate::trading) fn prepare_with_attribution<'a>(
        &self,
        network: Network,
        symbol: impl Into<OrderRules<'a>>,
        builder: Option<OrderBuilder>,
    ) -> Result<PreparedAction> {
        let symbol = &symbol.into();
        symbol.check_market(Market::Perps)?;
        let (values, mut preview) = self.entry.order_values(Market::Perps, symbol)?;
        if self.entry.reduce_only || !(1..=2).contains(&self.stops.len()) {
            return Err(invalid(
                "a bracket needs a non-reduce-only entry and one or two stops",
            ));
        }
        if let [first, second] = self.stops.as_slice()
            && (first.stop_type == second.stop_type
                || first.client_order_id == second.client_order_id)
        {
            return Err(invalid(
                "bracket stops must have different types and client order IDs",
            ));
        }
        let opposite = match self.entry.side {
            Side::Buy => Side::Sell,
            Side::Sell => Side::Buy,
        };
        let entry_quantity = match self.entry.order {
            OrderKind::Limit { quantity, .. }
            | OrderKind::MarketQuantity { quantity }
            | OrderKind::MarketQuantityWithProtection { quantity, .. } => Some(quantity),
            OrderKind::MarketFunds { .. } | OrderKind::MarketFundsWithProtection { .. } => None,
        };
        let mut items = vec![PerpsOrderItem {
            client_id: self.entry.client_order_id.clone(),
            modifier: 3,
            values,
            stop: None,
            reduce_only: false,
            position_side: 1,
        }];
        let mut stops = Vec::with_capacity(self.stops.len());
        for stop in &self.stops {
            if stop.client_order_id == self.entry.client_order_id {
                return Err(invalid("entry and stop client order IDs must differ"));
            }
            let (item, view) = stop.item(opposite, true, 4, symbol, entry_quantity)?;
            items.push(item);
            stops.push(view);
        }
        preview["stops"] = json!(stops);
        let references: Vec<_> = items.iter().map(|item| item.client_id.to_owned()).collect();
        perps_order(
            network,
            self.entry.account_id,
            symbol,
            items,
            builder,
            preview,
            references.join(","),
        )
        .map(|action| action.with_batch(references))
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct StopValues {
    stop_price: String,
    stop_type: u8,
    trigger_type: u8,
}
