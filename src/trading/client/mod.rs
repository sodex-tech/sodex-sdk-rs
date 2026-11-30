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
            return Err(transport::gateway_http_error(response, kind).await);
        }
        let envelope: Value = response.json().await.map_err(|error| {
            if error.is_decode() {
                Error::new(ErrorKind::DecodeFailed, "invalid trading response JSON")
            } else {
                transport::read_error(error)
            }
        })?;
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
        let data = envelope.get("data").cloned().ok_or_else(|| {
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

fn history_pairs<'a>(query: &HistoryQuery<'a>) -> Vec<(&'static str, String)> {
    [
        ("accountID", query.account_id.map(|v| v.to_string())),
        ("symbol", query.symbol.map(str::to_owned)),
        ("limit", query.limit.map(|v| v.to_string())),
        ("startTime", query.start_time.map(|v| v.to_string())),
        ("endTime", query.end_time.map(|v| v.to_string())),
    ]
    .into_iter()
    .filter_map(|(key, value)| value.map(|value| (key, value)))
    .collect()
}

fn perps_only() -> Error {
    Error::new(
        ErrorKind::InvalidInput,
        "query is available for perpetual futures",
    )
}
