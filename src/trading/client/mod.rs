use crate::{Error, ErrorKind, Market, NetworkConfig, Result, transport};

use reqwest::Client;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use url::Url;

mod account;
mod market;
mod receipts;
mod submit;
pub mod trader;
mod user;

pub use account::AccountQuery;
pub use market::MarketQuery;
pub use receipts::{BatchItem, Submission};
pub use user::UserQuery;

#[derive(Clone)]
pub struct TradingClient {
    config: NetworkConfig,
    http: Client,
    instruments: trader::InstrumentCache,
}

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryQuery<'a> {
    #[serde(rename = "accountID", skip_serializing_if = "Option::is_none")]
    pub account_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_time: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_time: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_twaps: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_dcas: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_funds: Option<bool>,
}

impl TradingClient {
    pub fn new(config: NetworkConfig) -> Result<Self> {
        Ok(Self::with_http_client(config, transport::client()?))
    }

    /// Connect to the default mainnet Trading endpoints.
    pub fn mainnet() -> Result<Self> {
        Self::new(NetworkConfig::default())
    }

    /// Connect to the same default testnet endpoints used by the CLI.
    pub fn testnet() -> Result<Self> {
        Self::new(NetworkConfig::new(crate::Network::Testnet))
    }

    pub fn with_http_client(config: NetworkConfig, http: Client) -> Self {
        Self {
            config,
            http,
            instruments: Default::default(),
        }
    }

    pub fn config(&self) -> &NetworkConfig {
        &self.config
    }

    async fn get_market<T: DeserializeOwned>(
        &self,
        market: Market,
        segments: &[&str],
        query: &impl Serialize,
    ) -> Result<T> {
        self.get(&self.config.trading(market), segments, query)
            .await
    }

    async fn get<T: DeserializeOwned>(
        &self,
        base: &Url,
        segments: &[&str],
        query: &impl Serialize,
    ) -> Result<T> {
        let response = self
            .http
            .get(transport::route(base, segments)?)
            .header(reqwest::header::ACCEPT, "application/json")
            .query(query)
            .send()
            .await
            .map_err(transport::read_error)?;
        let status = response.status();
        if !status.is_success() {
            let kind = if status.is_server_error()
                || status.is_redirection()
                || status == reqwest::StatusCode::REQUEST_TIMEOUT
            {
                ErrorKind::ConnectionFailed
            } else {
                ErrorKind::BusinessRejected
            };
            return Err(transport::gateway_http_error(
                response,
                kind,
                self.config.max_response_bytes(),
            )
            .await);
        }
        let mut envelope =
            transport::read_json_bounded(response, self.config.max_response_bytes(), None).await?;
        let code = envelope
            .get("code")
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                Error::new(ErrorKind::DecodeFailed, "trading response is missing code")
            })?;
        if code != 0 {
            let message = envelope
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("request rejected");
            if message.starts_with("internal server error:") {
                return Err(Error::new(ErrorKind::ConnectionFailed, message));
            }
            return Err(Error::new(
                ErrorKind::BusinessRejected,
                format!("trading code {code}: {message}"),
            ));
        }
        let data = envelope.get_mut("data").map(Value::take).ok_or_else(|| {
            Error::new(ErrorKind::DecodeFailed, "trading response is missing data")
        })?;
        serde_json::from_value(data).map_err(|error| {
            Error::new(
                ErrorKind::DecodeFailed,
                format!("invalid trading data: {error}"),
            )
        })
    }
}

impl HistoryQuery<'_> {
    fn params(&self, order_history: Option<Market>) -> Vec<(&'static str, String)> {
        let mut params: Vec<_> = [
            ("accountID", self.account_id.map(|v| v.to_string())),
            ("symbol", self.symbol.map(str::to_owned)),
            ("limit", self.limit.map(|v| v.to_string())),
            ("startTime", self.start_time.map(|v| v.to_string())),
            ("endTime", self.end_time.map(|v| v.to_string())),
        ]
        .into_iter()
        .filter_map(|(key, value)| value.map(|value| (key, value)))
        .collect();
        if let Some(market) = order_history {
            params.extend(
                [
                    ("includeTwaps", self.include_twaps),
                    ("includeDcas", self.include_dcas),
                    (
                        "includeFunds",
                        self.include_funds.filter(|_| market == Market::Spot),
                    ),
                ]
                .into_iter()
                .filter_map(|(key, value)| value.map(|value| (key, value.to_string()))),
            );
        }
        params
    }
}

fn perps_only() -> Error {
    Error::new(
        ErrorKind::InvalidInput,
        "query is available for perpetual futures",
    )
}
