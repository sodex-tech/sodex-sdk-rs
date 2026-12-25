use super::TradingClient;

use crate::trading::models::rest::{account::FeeRate, user as model};
use crate::{Address, Market, Result, transport};

use serde_json::Value;

#[derive(Debug, Clone, Copy)]
pub enum UserQuery {
    Subaccounts,
    EvmBalances,
    Builders,
    BuilderSummary,
    BuilderDailyChart,
    RateLimit,
}

impl TradingClient {
    /// Compatibility raw query. For typed results see [Self::subaccounts].
    pub async fn user(
        &self,
        address: Address,
        kind: UserQuery,
        query: &[(&str, &str)],
    ) -> Result<Value> {
        self.user_json(address, kind, query).await
    }

    /// Read the gateway JSON payload, including unmodeled fields.
    pub async fn user_json(
        &self,
        address: Address,
        kind: UserQuery,
        query: &[(&str, &str)],
    ) -> Result<Value> {
        use UserQuery::*;
        let tail: &[&str] = match kind {
            Subaccounts => &["subaccounts"],
            EvmBalances => &["evm-balances"],
            Builders => &["builders"],
            BuilderSummary => &["builder", "summary"],
            BuilderDailyChart => &["builder", "daily-chart"],
            RateLimit => &["ratelimit"],
        };
        self.get_user(address, tail, query).await
    }

    async fn get_user(
        &self,
        user: Address,
        tail: &[&str],
        query: &[(&str, &str)],
    ) -> Result<Value> {
        let address = user.to_string();
        let mut route = vec!["api", "v1", "user", &address];
        route.extend_from_slice(tail);
        self.get(self.config.gateway(), &route, &query).await
    }

    /// Compatibility raw query. For typed results see [Self::announcement_list].
    pub async fn announcements(&self, id: Option<u64>, query: &[(&str, &str)]) -> Result<Value> {
        self.announcements_json(id, query).await
    }

    /// Read the gateway JSON payload, including unmodeled fields.
    pub async fn announcements_json(
        &self,
        id: Option<u64>,
        query: &[(&str, &str)],
    ) -> Result<Value> {
        let id = id.map(|id| id.to_string());
        let mut route = vec!["api", "v1", "announcements"];
        if let Some(id) = &id {
            route.extend(["detail", id]);
        }
        self.get(self.config.gateway(), &route, &query).await
    }

    pub async fn subaccounts(&self, address: Address) -> Result<model::UserSubaccounts> {
        transport::decode_data(self.user_json(address, UserQuery::Subaccounts, &[]).await?)
    }

    pub async fn evm_balances(&self, address: Address) -> Result<model::EVMAccountBalances> {
        transport::decode_data(self.user_json(address, UserQuery::EvmBalances, &[]).await?)
    }

    /// Read the wallet's fee rates for a market, optionally scoped to a symbol.
    pub async fn user_fee_rate(
        &self,
        market: Market,
        user: Address,
        symbol: Option<&str>,
    ) -> Result<FeeRate> {
        let mut query = vec![("market", market.name())];
        query.extend(symbol.map(|symbol| ("symbol", symbol)));
        transport::decode_data(self.get_user(user, &["fee-rate"], &query).await?)
    }

    pub async fn builders(&self, address: Address) -> Result<model::Builders> {
        transport::decode_data(self.user_json(address, UserQuery::Builders, &[]).await?)
    }

    /// A gateway with no statistics for the account returns `None`.
    pub async fn builder_summary(
        &self,
        address: Address,
        query: &[(&str, &str)],
    ) -> Result<Option<model::BuilderFeeStats>> {
        transport::decode_data(
            self.user_json(address, UserQuery::BuilderSummary, query)
                .await?,
        )
    }

    pub async fn builder_daily_chart(
        &self,
        address: Address,
        query: &[(&str, &str)],
    ) -> Result<Vec<model::BuilderFeeDailyStats>> {
        transport::decode_data(
            self.user_json(address, UserQuery::BuilderDailyChart, query)
                .await?,
        )
    }

    pub async fn transaction_quota(
        &self,
        address: Address,
    ) -> Result<model::UserTransactionQuotaStats> {
        transport::decode_data(self.user_json(address, UserQuery::RateLimit, &[]).await?)
    }

    pub async fn announcement_list(
        &self,
        query: &[(&str, &str)],
    ) -> Result<model::AnnouncementList> {
        transport::decode_data(self.announcements_json(None, query).await?)
    }

    pub async fn announcement_detail(
        &self,
        id: u64,
        query: &[(&str, &str)],
    ) -> Result<model::AnnouncementDetail> {
        transport::decode_data(self.announcements_json(Some(id), query).await?)
    }

    /// Compatibility raw query. For typed results see [Self::account_api_keys].
    pub async fn api_keys(
        &self,
        market: Market,
        owner: Address,
        account_id: Option<u64>,
    ) -> Result<Value> {
        self.api_keys_json(market, owner, account_id, None).await
    }

    /// Read the gateway JSON payload for an account's API keys, optionally filtered by name.
    pub async fn api_keys_json(
        &self,
        market: Market,
        owner: Address,
        account_id: Option<u64>,
        name: Option<&str>,
    ) -> Result<Value> {
        let account_id = account_id.map(|id| id.to_string());
        let query: Vec<_> = [("accountID", account_id.as_deref()), ("name", name)]
            .into_iter()
            .filter_map(|(key, value)| value.map(|value| (key, value)))
            .collect();
        self.get_market(
            market,
            &["accounts", &owner.to_string(), "api-keys"],
            &query,
        )
        .await
    }

    /// Read the API key registrations attached to one account and market, optionally filtered by name.
    pub async fn account_api_keys(
        &self,
        market: Market,
        owner: Address,
        account_id: Option<u64>,
        name: Option<&str>,
    ) -> Result<Vec<model::AccountApiKey>> {
        transport::decode_data(self.api_keys_json(market, owner, account_id, name).await?)
    }

    /// Compatibility raw query. For typed results see [Self::registered_api_keys].
    pub async fn registered_keys(&self, owner: Address, query: &[(&str, &str)]) -> Result<Value> {
        self.registered_keys_json(owner, query).await
    }

    /// Read the wallet's raw API key registrations by market.
    pub async fn registered_keys_json(
        &self,
        owner: Address,
        query: &[(&str, &str)],
    ) -> Result<Value> {
        let gateway =
            crate::transport::Gateway::with_client(self.config().clone(), self.http.clone());
        let request = gateway.get(
            &["api", "v1", "user", &owner.to_string(), "api-keys"],
            &query,
        )?;
        gateway.data(request, None).await
    }

    /// Read the wallet's API key registrations grouped by market.
    pub async fn registered_api_keys(
        &self,
        owner: Address,
        query: &[(&str, &str)],
    ) -> Result<model::AccountApiKeys> {
        crate::transport::decode_data(self.registered_keys_json(owner, query).await?)
    }
}
