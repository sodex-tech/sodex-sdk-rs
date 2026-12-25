use super::{HistoryQuery, TradingClient, perps_only};

use crate::trading::models::{
    rest::{account as model, orders},
    snapshot,
};
use crate::trading::signing::OrderReference;
use crate::{Address, Market, Result, transport};
use crate::{Error, ErrorKind};

use serde_json::Value;

pub(super) const LOOKUP_HISTORY_LIMIT: u32 = 500;

#[derive(Debug, Clone, Copy)]
pub enum AccountQuery {
    State,
    Balances,
    Orders,
    OrderHistory,
    Trades,
    Positions,
    PositionHistory,
    FeeRate,
    Fundings,
    Liquidations,
    Twaps,
    TwapHistory,
    TwapTrades,
    Dcas,
    DcaHistory,
    DcaTrades,
}

impl TradingClient {
    /// Compatibility raw query. For typed results see [Self::spot_balances].
    pub async fn account(
        &self,
        market: Market,
        address: Address,
        kind: AccountQuery,
        query: &HistoryQuery<'_>,
    ) -> Result<Value> {
        self.account_json(market, address, kind, query).await
    }

    /// Read the gateway JSON payload, including unmodeled fields.
    pub async fn account_json(
        &self,
        market: Market,
        address: Address,
        kind: AccountQuery,
        query: &HistoryQuery<'_>,
    ) -> Result<Value> {
        use AccountQuery::*;
        if market == Market::Spot
            && matches!(kind, Positions | PositionHistory | Fundings | Liquidations)
        {
            return Err(perps_only());
        }
        let address = address.to_string();
        let mut route = vec!["accounts", &address];
        route.extend_from_slice(match kind {
            State => &["state"],
            Balances => &["balances"],
            Orders => &["orders"],
            OrderHistory => &["orders", "history"],
            Trades => &["trades"],
            Positions => &["positions"],
            PositionHistory => &["positions", "history"],
            FeeRate => &["fee-rate"],
            Fundings => &["fundings"],
            Liquidations => &["liquidations"],
            Twaps => &["twaps"],
            TwapHistory => &["twaps", "history"],
            TwapTrades => &["twaps", "trades"],
            Dcas => &["dcas"],
            DcaHistory => &["dcas", "history"],
            DcaTrades => &["dcas", "trades"],
        });
        let account = HistoryQuery {
            account_id: query.account_id,
            ..Default::default()
        };
        let projected = match kind {
            State | Balances | Positions => account,
            Orders | Twaps | Dcas | FeeRate => HistoryQuery {
                symbol: query.symbol,
                ..account
            },
            TwapHistory | TwapTrades | DcaHistory | DcaTrades | Liquidations => HistoryQuery {
                limit: query.limit,
                ..account
            },
            PositionHistory | Fundings => HistoryQuery {
                symbol: query.symbol,
                account_id: query.account_id,
                ..query.time_range()
            },
            OrderHistory | Trades => HistoryQuery {
                include_funds: query.include_funds.filter(|_| market == Market::Spot),
                ..query.clone()
            },
        };
        self.get_market(market, &route, &projected).await
    }

    pub async fn spot_balances(
        &self,
        address: Address,
        query: &HistoryQuery<'_>,
    ) -> Result<model::SpotAccountBalances> {
        transport::decode_data(
            self.account_json(Market::Spot, address, AccountQuery::Balances, query)
                .await?,
        )
    }

    pub async fn perps_balances(
        &self,
        address: Address,
        query: &HistoryQuery<'_>,
    ) -> Result<model::PerpsAccountBalances> {
        transport::decode_data(
            self.account_json(Market::Perps, address, AccountQuery::Balances, query)
                .await?,
        )
    }

    pub async fn perps_positions(
        &self,
        address: Address,
        query: &HistoryQuery<'_>,
    ) -> Result<model::PerpsAccountPositions> {
        transport::decode_data(
            self.account_json(Market::Perps, address, AccountQuery::Positions, query)
                .await?,
        )
    }

    pub async fn perps_position_history(
        &self,
        address: Address,
        query: &HistoryQuery<'_>,
    ) -> Result<Vec<model::PerpsPosition>> {
        transport::decode_data(
            self.account_json(Market::Perps, address, AccountQuery::PositionHistory, query)
                .await?,
        )
    }

    pub async fn spot_open_orders(
        &self,
        address: Address,
        query: &HistoryQuery<'_>,
    ) -> Result<orders::SpotAccountOpenOrders> {
        transport::decode_data(
            self.account_json(Market::Spot, address, AccountQuery::Orders, query)
                .await?,
        )
    }

    pub async fn perps_open_orders(
        &self,
        address: Address,
        query: &HistoryQuery<'_>,
    ) -> Result<orders::PerpsAccountOpenOrders> {
        transport::decode_data(
            self.account_json(Market::Perps, address, AccountQuery::Orders, query)
                .await?,
        )
    }

    pub async fn spot_order_history(
        &self,
        address: Address,
        query: &HistoryQuery<'_>,
    ) -> Result<Vec<orders::SpotOrder>> {
        transport::decode_data(
            self.account_json(Market::Spot, address, AccountQuery::OrderHistory, query)
                .await?,
        )
    }

    pub async fn perps_order_history(
        &self,
        address: Address,
        query: &HistoryQuery<'_>,
    ) -> Result<Vec<orders::PerpsOrder>> {
        transport::decode_data(
            self.account_json(Market::Perps, address, AccountQuery::OrderHistory, query)
                .await?,
        )
    }

    pub async fn account_trades(
        &self,
        market: Market,
        address: Address,
        query: &HistoryQuery<'_>,
    ) -> Result<Vec<orders::AccountTrade>> {
        transport::decode_data(
            self.account_json(market, address, AccountQuery::Trades, query)
                .await?,
        )
    }

    pub async fn account_fee_rate(
        &self,
        market: Market,
        address: Address,
        query: &HistoryQuery<'_>,
    ) -> Result<model::FeeRate> {
        transport::decode_data(
            self.account_json(market, address, AccountQuery::FeeRate, query)
                .await?,
        )
    }

    pub async fn perps_fundings(
        &self,
        address: Address,
        query: &HistoryQuery<'_>,
    ) -> Result<Vec<model::PerpsFunding>> {
        transport::decode_data(
            self.account_json(Market::Perps, address, AccountQuery::Fundings, query)
                .await?,
        )
    }

    pub async fn perps_liquidations(
        &self,
        address: Address,
        query: &HistoryQuery<'_>,
    ) -> Result<Vec<model::PerpsLiquidation>> {
        transport::decode_data(
            self.account_json(Market::Perps, address, AccountQuery::Liquidations, query)
                .await?,
        )
    }

    pub async fn active_twaps(
        &self,
        market: Market,
        address: Address,
        query: &HistoryQuery<'_>,
    ) -> Result<orders::AccountTwapOrders> {
        transport::decode_data(
            self.account_json(market, address, AccountQuery::Twaps, query)
                .await?,
        )
    }

    pub async fn active_dcas(
        &self,
        market: Market,
        address: Address,
        query: &HistoryQuery<'_>,
    ) -> Result<orders::AccountDcaOrders> {
        transport::decode_data(
            self.account_json(market, address, AccountQuery::Dcas, query)
                .await?,
        )
    }

    /// Decode the current Spot account snapshot, including orders and available strategy state.
    pub async fn spot_account_state(
        &self,
        address: Address,
        query: &HistoryQuery<'_>,
    ) -> Result<snapshot::SpotAccountState> {
        transport::decode_data(
            self.account_json(Market::Spot, address, AccountQuery::State, query)
                .await?,
        )
    }

    /// Decode the current Perps account snapshot, including margin, positions and orders.
    pub async fn perps_account_state(
        &self,
        address: Address,
        query: &HistoryQuery<'_>,
    ) -> Result<snapshot::PerpsAccountState> {
        transport::decode_data(
            self.account_json(Market::Perps, address, AccountQuery::State, query)
                .await?,
        )
    }

    pub async fn twap_history(
        &self,
        market: Market,
        address: Address,
        query: &HistoryQuery<'_>,
    ) -> Result<Vec<orders::AccountTwapOrder>> {
        transport::decode_data(
            self.account_json(market, address, AccountQuery::TwapHistory, query)
                .await?,
        )
    }

    pub async fn twap_trades(
        &self,
        market: Market,
        address: Address,
        query: &HistoryQuery<'_>,
    ) -> Result<Vec<orders::AccountTrade>> {
        transport::decode_data(
            self.account_json(market, address, AccountQuery::TwapTrades, query)
                .await?,
        )
    }

    pub async fn dca_history(
        &self,
        market: Market,
        address: Address,
        query: &HistoryQuery<'_>,
    ) -> Result<Vec<orders::AccountDcaOrder>> {
        transport::decode_data(
            self.account_json(market, address, AccountQuery::DcaHistory, query)
                .await?,
        )
    }

    pub async fn dca_trades(
        &self,
        market: Market,
        address: Address,
        query: &HistoryQuery<'_>,
    ) -> Result<Vec<orders::AccountTrade>> {
        transport::decode_data(
            self.account_json(market, address, AccountQuery::DcaTrades, query)
                .await?,
        )
    }

    /// Compatibility raw lookup across open orders and a bounded history window.
    /// For a typed result see [super::trader::MarketTrader::find_order].
    pub async fn find_order(
        &self,
        market: Market,
        owner: Address,
        account_id: u64,
        symbol: &str,
        reference: &OrderReference,
    ) -> Result<Option<Value>> {
        self.find_order_json(market, owner, account_id, symbol, reference)
            .await
    }

    /// Search open orders and a bounded history page, preserving unmodeled Gateway fields.
    pub async fn find_order_json(
        &self,
        market: Market,
        owner: Address,
        account_id: u64,
        symbol: &str,
        reference: &OrderReference,
    ) -> Result<Option<Value>> {
        reference.validate_lookup()?;
        let references_match = |order: &&Value| {
            order_identity_matches(
                symbol,
                reference,
                order["symbol"].as_str(),
                order["orderID"].as_u64(),
                order["clOrdID"].as_str(),
            )
        };
        let query = HistoryQuery {
            account_id: Some(account_id),
            symbol: Some(symbol),
            ..Default::default()
        };
        let open = self
            .account(market, owner, AccountQuery::Orders, &query)
            .await?;
        match open.get("orders") {
            Some(Value::Array(orders)) => {
                if let Some(order) = orders.iter().find(references_match) {
                    return Ok(Some(order.clone()));
                }
            }
            Some(Value::Null) => {} // Same empty-list representation accepted by the typed snapshots.
            _ => {
                return Err(Error::new(
                    ErrorKind::DecodeFailed,
                    "open-order response is missing orders",
                ));
            }
        }
        let query = query.for_order_lookup(market);
        let history = self
            .account(market, owner, AccountQuery::OrderHistory, &query)
            .await?;
        let history = history
            .as_array()
            .ok_or_else(|| Error::new(ErrorKind::DecodeFailed, "order history is not a list"))?;
        Ok(history.iter().find(references_match).cloned())
    }
}

impl HistoryQuery<'_> {
    pub(super) fn for_order_lookup(self, market: Market) -> Self {
        Self {
            limit: Some(LOOKUP_HISTORY_LIMIT),
            include_twaps: Some(true),
            include_dcas: Some(true),
            include_funds: (market == Market::Spot).then_some(true),
            ..self
        }
    }
}

pub(super) fn order_identity_matches(
    symbol: &str,
    reference: &OrderReference,
    row_symbol: Option<&str>,
    order_id: Option<u64>,
    client_id: Option<&str>,
) -> bool {
    row_symbol.is_some_and(|name| !name.is_empty() && name.eq_ignore_ascii_case(symbol))
        && match reference {
            OrderReference::Id(id) => *id != 0 && order_id == Some(*id),
            OrderReference::ClientId(id) => !id.trim().is_empty() && client_id == Some(id),
        }
}
