use crate::{Error, ErrorKind, Market, NetworkConfig, Result, transport};

use reqwest::Client;
use serde::Serialize;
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

struct Envelope {
    data: Option<Value>,
    timestamp: Option<u64>,
}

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

    async fn get_market(
        &self,
        market: Market,
        segments: &[&str],
        query: &impl Serialize,
    ) -> Result<Value> {
        self.get(&self.config.trading(market), segments, query)
            .await
    }

    async fn get(&self, base: &Url, segments: &[&str], query: &impl Serialize) -> Result<Value> {
        let response = self.get_envelope(base, segments, query).await?;
        // Return the parsed payload directly. Deserializing Value into Value can reformat numbers.
        response
            .data
            .ok_or_else(|| Error::new(ErrorKind::DecodeFailed, "trading response is missing data"))
    }

    async fn get_envelope(
        &self,
        base: &Url,
        segments: &[&str],
        query: &impl Serialize,
    ) -> Result<Envelope> {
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
            let message = envelope["error"].as_str().unwrap_or("request rejected");
            let kind = trading_error_kind(code, message);
            let message = if kind == ErrorKind::BusinessRejected {
                format!("trading code {code}: {message}")
            } else {
                message.to_owned()
            };
            return Err(Error::new(kind, message));
        }
        Ok(Envelope {
            data: envelope.get_mut("data").map(Value::take),
            timestamp: envelope["timestamp"].as_u64(),
        })
    }
}

fn trading_error_kind(code: i64, message: &str) -> ErrorKind {
    // Market lookup uses the internal-error prefix even when retrying cannot find the symbol.
    if message == "internal server error: symbol not found" {
        ErrorKind::BusinessRejected
    } else if code == 500
        || message == "failed to query EVM balances"
        || message.starts_with("internal server error:")
    {
        // Perps klines and EVM reads can report upstream failures inside HTTP 200 envelopes.
        ErrorKind::ConnectionFailed
    } else {
        ErrorKind::BusinessRejected
    }
}

impl HistoryQuery<'_> {
    fn time_range(&self) -> Self {
        Self {
            limit: self.limit,
            start_time: self.start_time,
            end_time: self.end_time,
            ..Default::default()
        }
    }
}

fn perps_only() -> Error {
    Error::new(
        ErrorKind::InvalidInput,
        "query is available for perpetual futures",
    )
}
