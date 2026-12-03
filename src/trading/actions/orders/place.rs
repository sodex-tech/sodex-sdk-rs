use super::{
    batch::OrderBody,
    conditional::StopValues,
    validation::{
        invalid, limit_notional, validate_account, validate_funds, validate_identifier,
        validate_price, validate_quantity,
    },
};

use crate::trading::{
    actions::prepared::PreparedAction,
    models::rest::market::{OrderRules, PerpsSymbol, SpotSymbol},
};
use crate::{Decimal, Market, Network, Result};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Side {
    Buy = 1,
    Sell = 2,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum TimeInForce {
    Gtc = 1,
    Ioc = 3,
    PostOnly = 4,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum OrderKind {
    Limit {
        #[serde(deserialize_with = "crate::trading::actions::exact_decimal")]
        price: Decimal,
        #[serde(deserialize_with = "crate::trading::actions::exact_decimal")]
        quantity: Decimal,
        time_in_force: TimeInForce,
    },
    MarketQuantity {
        #[serde(deserialize_with = "crate::trading::actions::exact_decimal")]
        quantity: Decimal,
    },
    MarketFunds {
        #[serde(deserialize_with = "crate::trading::actions::exact_decimal")]
        funds: Decimal,
    },
}

/// Builder attribution and requested fee for an order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct OrderBuilder {
    pub id: u64,
    /// Fee in tenths of a basis point. The trader's approved maximum still applies.
    pub fee: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrderRequest {
    pub account_id: u64,
    pub client_order_id: String,
    pub side: Side,
    pub order: OrderKind,
    pub reduce_only: bool,
}

impl OrderRequest {
    /// Prepare using metadata returned by TradingClient::spot_symbols.
    pub fn prepare_spot(&self, network: Network, symbol: &SpotSymbol) -> Result<PreparedAction> {
        self.prepare(network, Market::Spot, symbol)
    }

    /// Prepare using metadata returned by TradingClient::perps_symbols.
    pub fn prepare_perps(&self, network: Network, symbol: &PerpsSymbol) -> Result<PreparedAction> {
        self.prepare(network, Market::Perps, symbol)
    }

    pub fn prepare<'a>(
        &self,
        network: Network,
        market: Market,
        symbol: impl Into<OrderRules<'a>>,
    ) -> Result<PreparedAction> {
        self.prepare_order(network, market, symbol, None)
    }

    /// Prepare an order that explicitly attributes its execution fee to a builder.
    pub fn prepare_with_builder<'a>(
        &self,
        network: Network,
        market: Market,
        symbol: impl Into<OrderRules<'a>>,
        builder: OrderBuilder,
    ) -> Result<PreparedAction> {
        self.prepare_order(network, market, symbol, Some(builder))
    }

    fn prepare_order<'a>(
        &self,
        network: Network,
        market: Market,
        symbol: impl Into<OrderRules<'a>>,
        builder: Option<OrderBuilder>,
    ) -> Result<PreparedAction> {
        let symbol = &symbol.into();
        symbol.check_market(market)?;
        let (values, preview) = self.order_values(market, symbol)?;
        let client_id = self.client_order_id.as_str();
        match market {
            Market::Spot => OrderBody::SpotOrder {
                account_id: self.account_id,
                orders: vec![SpotOrderItem {
                    symbol_id: symbol.id,
                    client_id: client_id.to_owned(),
                    values,
                }],
                builder,
            }
            .prepare(network, preview, client_id.to_owned()),
            Market::Perps => perps_order(
                network,
                self.account_id,
                symbol,
                vec![PerpsOrderItem {
                    client_id: client_id.to_owned(),
                    modifier: 1,
                    values,
                    stop: None,
                    reduce_only: self.reduce_only,
                    position_side: 1,
                }],
                builder,
                preview,
                client_id.to_owned(),
            ),
        }
    }

    pub(super) fn order_values(
        &self,
        market: Market,
        symbol: &OrderRules<'_>,
    ) -> Result<(OrderValues, Value)> {
        validate_account(self.account_id)?;
        validate_identifier(&self.client_order_id)?;
        if symbol.status != "TRADING" {
            return Err(invalid("symbol is not open for trading"));
        }
        if market == Market::Spot && self.reduce_only {
            return Err(invalid("reduce-only applies to perpetual futures"));
        }
        let (kind, time_in_force, price, quantity, funds, notional) = match self.order {
            OrderKind::Limit {
                price,
                quantity,
                time_in_force,
            } => {
                validate_price(price, symbol, "price")?;
                validate_quantity(quantity, symbol, false)?;
                let notional = limit_notional(price, quantity, symbol, self.reduce_only)?;
                (
                    1,
                    time_in_force,
                    Some(price),
                    Some(quantity),
                    None,
                    Some(notional),
                )
            }
            OrderKind::MarketQuantity { quantity } => {
                validate_quantity(quantity, symbol, true)?;
                (2, TimeInForce::Ioc, None, Some(quantity), None, None)
            }
            OrderKind::MarketFunds { funds } => {
                if market == Market::Spot && self.side == Side::Sell {
                    return Err(invalid("Spot market funds apply to buy orders"));
                }
                validate_funds(funds, symbol, !self.reduce_only)?;
                (2, TimeInForce::Ioc, None, None, Some(funds), None)
            }
        };
        let values = OrderValues {
            side: self.side as u8,
            kind,
            time_in_force: time_in_force as u8,
            price: price.map(|n| n.normalize().to_string()),
            quantity: quantity.map(|n| n.normalize().to_string()),
            funds: funds.map(|n| n.normalize().to_string()),
        };
        let client_id = self.client_order_id.as_str();
        let preview = json!({
            "account_id": self.account_id, "symbol": symbol.name, "symbol_id": symbol.id,
            "client_order_id": client_id, "side": self.side,
            "order_type": if kind == 1 { "limit" } else { "market" },
            "time_in_force": time_in_force,
            "quantity": quantity, "quantity_unit": symbol.base_coin,
            "price": price, "funds": funds, "quote_unit": symbol.quote_coin,
            "estimated_notional": notional,
            "notional_basis": notional.map(|_| "limit_price_times_quantity"),
            "reduce_only": self.reduce_only,
        });

        Ok((values, preview))
    }
}

pub(super) fn perps_order(
    network: Network,
    account_id: u64,
    symbol: &OrderRules<'_>,
    orders: Vec<PerpsOrderItem>,
    builder: Option<OrderBuilder>,
    preview: Value,
    reference: String,
) -> Result<PreparedAction> {
    OrderBody::PerpsOrder {
        account_id,
        symbol_id: symbol.id,
        orders,
        builder,
    }
    .prepare(network, preview, reference)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct OrderValues {
    pub(super) side: u8,
    #[serde(rename = "type")]
    pub(super) kind: u8,
    pub(super) time_in_force: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) price: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) quantity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) funds: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(in crate::trading::actions) struct SpotOrderItem {
    #[serde(rename = "symbolID")]
    symbol_id: u64,
    #[serde(rename = "clOrdID")]
    client_id: String,
    #[serde(flatten)]
    values: OrderValues,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::trading::actions) struct PerpsOrderItem {
    #[serde(rename = "clOrdID")]
    pub(super) client_id: String,
    pub(super) modifier: u8,
    #[serde(flatten)]
    pub(super) values: OrderValues,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub(super) stop: Option<StopValues>,
    pub(super) reduce_only: bool,
    pub(super) position_side: u8,
}
