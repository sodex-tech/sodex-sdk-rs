//! Wealth fund discovery, positions, market history and quotes.
use crate::{
    Address, NetworkConfig, Result,
    transport::{Gateway, decode_data},
};

use serde::Serialize;
use serde_json::Value;

pub mod types;

#[derive(Clone)]
pub struct WealthClient(Gateway);

#[derive(Clone, Copy)]
pub enum FundQuery {
    Info,
    PriceHistory,
    DcaHistory,
    TradingStatus,
}

#[derive(Clone, Copy)]
pub enum UserQuery {
    Positions,
    InFlight,
    Pnl,
    PnlHistory,
    Tvl,
    FundDetails,
    SubscriptionDetails,
    RecurringBuys,
    RecurringExecutions(u64),
}

impl WealthClient {
    pub fn new(config: NetworkConfig) -> Result<Self> {
        config.mainnet_only("Wealth")?;
        Ok(Self(Gateway::new(config)?))
    }

    pub fn with_http_client(config: NetworkConfig, http: reqwest::Client) -> Result<Self> {
        config.mainnet_only("Wealth")?;
        Ok(Self(Gateway::with_client(config, http)))
    }

    pub async fn health(&self) -> Result<Value> {
        self.get(&["health"], &()).await
    }

    /// Compatibility raw query. For typed results see [Self::fund_summaries].
    pub async fn funds(&self, query: &[(&str, &str)]) -> Result<Value> {
        self.funds_json(query).await
    }

    /// Read the gateway JSON payload, including unmodeled fields.
    pub async fn funds_json(&self, query: &[(&str, &str)]) -> Result<Value> {
        self.get(&["funds"], &query).await
    }

    /// Compatibility raw query. For typed results see [Self::market_quotes].
    pub async fn markets(&self, query: &[(&str, &str)]) -> Result<Value> {
        self.markets_json(query).await
    }

    /// Read the gateway JSON payload, including unmodeled fields.
    pub async fn markets_json(&self, query: &[(&str, &str)]) -> Result<Value> {
        self.get(&["markets"], &query).await
    }

    /// Compatibility raw query. For typed results see [Self::fund_detail].
    pub async fn fund(&self, id: &str, kind: FundQuery, query: &[(&str, &str)]) -> Result<Value> {
        self.fund_json(id, kind, query).await
    }

    /// Read the gateway JSON payload, including unmodeled fields.
    pub async fn fund_json(
        &self,
        id: &str,
        kind: FundQuery,
        query: &[(&str, &str)],
    ) -> Result<Value> {
        let mut path = vec!["funds", id];
        match kind {
            FundQuery::Info => {}
            FundQuery::PriceHistory => path.push("price-history"),
            FundQuery::DcaHistory => path.push("dca-history"),
            FundQuery::TradingStatus => path.push("trading-status"),
        }
        self.get(&path, &query).await
    }

    /// Compatibility raw query. For typed results see [Self::positions].
    pub async fn user(
        &self,
        owner: Address,
        kind: UserQuery,
        query: &[(&str, &str)],
    ) -> Result<Value> {
        self.user_json(owner, kind, query).await
    }

    /// Read the gateway JSON payload, including unmodeled fields.
    pub async fn user_json(
        &self,
        owner: Address,
        kind: UserQuery,
        query: &[(&str, &str)],
    ) -> Result<Value> {
        let endpoint = match kind {
            UserQuery::Positions => "positions",
            UserQuery::InFlight => "in-flight",
            UserQuery::Pnl => "pnl",
            UserQuery::PnlHistory => "pnl-history",
            UserQuery::Tvl => "tvl",
            UserQuery::FundDetails => "fund-details",
            UserQuery::SubscriptionDetails => "subscription-details",
            UserQuery::RecurringBuys => "recurring-buys",
            UserQuery::RecurringExecutions(index) => {
                return self
                    .recurring_executions_by_index(owner, &index.to_string(), query)
                    .await;
            }
        };
        self.get(&["users", &owner.to_string(), endpoint], &query)
            .await
    }

    pub async fn fund_summaries(&self, query: &[(&str, &str)]) -> Result<Vec<types::FundSummary>> {
        Ok(decode_data::<Option<Vec<_>>>(self.funds_json(query).await?)?.unwrap_or_default())
    }

    pub async fn market_quotes(&self, query: &[(&str, &str)]) -> Result<types::Markets> {
        decode_data(self.markets_json(query).await?)
    }

    pub async fn fund_detail(&self, id: &str, query: &[(&str, &str)]) -> Result<types::FundDetail> {
        decode_data(self.fund_json(id, FundQuery::Info, query).await?)
    }

    pub async fn fund_price_history(
        &self,
        id: &str,
        query: &[(&str, &str)],
    ) -> Result<types::PriceHistory> {
        decode_data(self.fund_json(id, FundQuery::PriceHistory, query).await?)
    }

    pub async fn fund_trading_status(&self, id: &str) -> Result<types::TradingStatus> {
        decode_data(self.fund_json(id, FundQuery::TradingStatus, &[]).await?)
    }

    pub async fn positions(
        &self,
        owner: Address,
        query: &[(&str, &str)],
    ) -> Result<types::Positions> {
        decode_data(self.user_json(owner, UserQuery::Positions, query).await?)
    }

    pub async fn fund_dca_history(
        &self,
        id: &str,
        query: &[(&str, &str)],
    ) -> Result<types::DcaHistory> {
        decode_data(self.fund_json(id, FundQuery::DcaHistory, query).await?)
    }

    pub async fn in_flight(
        &self,
        owner: Address,
        query: &[(&str, &str)],
    ) -> Result<types::InFlight> {
        decode_data(self.user_json(owner, UserQuery::InFlight, query).await?)
    }

    pub async fn pnl(&self, owner: Address, query: &[(&str, &str)]) -> Result<types::Pnl> {
        decode_data(self.user_json(owner, UserQuery::Pnl, query).await?)
    }

    pub async fn pnl_history(
        &self,
        owner: Address,
        query: &[(&str, &str)],
    ) -> Result<types::PnlHistory> {
        decode_data(self.user_json(owner, UserQuery::PnlHistory, query).await?)
    }

    pub async fn tvl(&self, owner: Address, query: &[(&str, &str)]) -> Result<types::Tvl> {
        decode_data(self.user_json(owner, UserQuery::Tvl, query).await?)
    }

    pub async fn fund_details(
        &self,
        owner: Address,
        query: &[(&str, &str)],
    ) -> Result<types::FundDetails> {
        decode_data(self.user_json(owner, UserQuery::FundDetails, query).await?)
    }

    pub async fn subscription_details(
        &self,
        owner: Address,
        query: &[(&str, &str)],
    ) -> Result<types::FundDetails> {
        decode_data(
            self.user_json(owner, UserQuery::SubscriptionDetails, query)
                .await?,
        )
    }

    pub async fn recurring_buys(
        &self,
        owner: Address,
        query: &[(&str, &str)],
    ) -> Result<types::RecurringBuys> {
        decode_data(
            self.user_json(owner, UserQuery::RecurringBuys, query)
                .await?,
        )
    }

    pub async fn recurring_executions(
        &self,
        owner: Address,
        plan_index: u64,
        query: &[(&str, &str)],
    ) -> Result<types::RecurringBuyExecutions> {
        self.user_recurring_executions_by_index(owner, &plan_index.to_string(), query)
            .await
    }

    /// Read executions using the gateway's opaque plan index, preserving its spelling.
    pub async fn recurring_executions_by_index(
        &self,
        owner: Address,
        plan_index: &str,
        query: &[(&str, &str)],
    ) -> Result<Value> {
        if plan_index.trim().is_empty()
            || matches!(plan_index, "." | "..")
            || plan_index.contains(['/', '\\', '?', '#'])
            || plan_index.chars().any(char::is_control)
        {
            return Err(crate::Error::new(
                crate::ErrorKind::InvalidInput,
                "plan index must be a non-empty URL path segment",
            ));
        }
        self.get(
            &[
                "users",
                &owner.to_string(),
                "recurring-buys",
                plan_index,
                "executions",
            ],
            &query,
        )
        .await
    }

    /// Decode executions without narrowing the plan index to a machine integer.
    pub async fn user_recurring_executions_by_index(
        &self,
        owner: Address,
        plan_index: &str,
        query: &[(&str, &str)],
    ) -> Result<types::RecurringBuyExecutions> {
        decode_data(
            self.recurring_executions_by_index(owner, plan_index, query)
                .await?,
        )
    }

    pub async fn legacy_assets(&self, fund: Option<&str>, query: &[(&str, &str)]) -> Result<Value> {
        match fund {
            Some(id) => self.get(&["asset", "info"], &[("fundId", id)]).await,
            None => self.get(&["asset", "list"], &query).await,
        }
    }

    pub async fn legacy_fund_list(
        &self,
        query: &[(&str, &str)],
    ) -> Result<Vec<types::WealthAssetListItem>> {
        decode_data(self.legacy_assets(None, query).await?)
    }

    pub async fn legacy_fund_info(&self, id: &str) -> Result<types::WealthAssetInfo> {
        decode_data(self.legacy_assets(Some(id), &[]).await?)
    }

    /// Obtain a quote from the documented RFQ service. The quote itself does not sign or execute it.
    pub async fn rfq_quote(&self, fund: &str, request: &Value) -> Result<Value> {
        self.request_quote(fund, request).await
    }

    /// Request a typed quote without signing or executing it.
    pub async fn rfq_quote_typed(
        &self,
        fund: &str,
        request: &types::RfqQuoteRequest,
    ) -> Result<types::RfqQuote> {
        decode_data(self.request_quote(fund, request).await?)
    }

    async fn request_quote(&self, fund: &str, request: &impl Serialize) -> Result<Value> {
        let paths = ["api", "v1", "wealth", "funds", fund, "rfq", "quote"];
        self.0.data(self.0.post(&paths, request)?, None).await
    }

    async fn get(&self, paths: &[&str], query: &impl Serialize) -> Result<Value> {
        let mut route = vec!["api", "v1", "wealth"];
        route.extend_from_slice(paths);
        self.0.data(self.0.get(&route, query)?, None).await
    }
}
