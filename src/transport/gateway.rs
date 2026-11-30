use super::{client, gateway_http_error, read_error, route};

use crate::{Error, ErrorKind, NetworkConfig, Result};

use reqwest::{Client, RequestBuilder};
use serde::Serialize;
use serde_json::Value;

#[derive(Clone)]
pub(crate) struct Gateway {
    config: NetworkConfig,
    http: Client,
}

impl Gateway {
    pub fn new(config: NetworkConfig) -> Result<Self> {
        Ok(Self::with_client(config, client()?))
    }

    pub fn with_client(config: NetworkConfig, http: Client) -> Self {
        Self { config, http }
    }

    pub fn get(&self, paths: &[&str], query: &impl Serialize) -> Result<RequestBuilder> {
        Ok(self
            .http
            .get(route(self.config.gateway(), paths)?)
            .query(query))
    }

    pub fn post(&self, paths: &[&str], body: &impl Serialize) -> Result<RequestBuilder> {
        Ok(self
            .http
            .post(route(self.config.gateway(), paths)?)
            .json(body))
    }

    pub async fn data(&self, request: RequestBuilder, reference: Option<&str>) -> Result<Value> {
        let envelope = self.envelope(request, reference).await?;
        Self::decode_envelope(envelope, reference)
    }

    pub(crate) fn decode_envelope(envelope: Value, reference: Option<&str>) -> Result<Value> {
        match envelope["code"].as_i64() {
            Some(0) => Ok(envelope.get("data").cloned().unwrap_or(Value::Null)),
            Some(code) => {
                let message = envelope["error"]
                    .as_str()
                    .unwrap_or("service rejected request");
                if message.starts_with("internal server error:") {
                    return Err(response_error(
                        reference,
                        ErrorKind::ConnectionFailed,
                        message,
                    ));
                }
                let error = Error::new(
                    ErrorKind::BusinessRejected,
                    format!("gateway code {code}: {message}"),
                );
                Err(if let Some(reference) = reference {
                    error.with_reference(reference)
                } else {
                    error
                })
            }
            None => Err(response_error(
                reference,
                ErrorKind::DecodeFailed,
                "response is missing gateway code",
            )),
        }
    }

    pub async fn envelope(
        &self,
        request: RequestBuilder,
        reference: Option<&str>,
    ) -> Result<Value> {
        let response = request
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(|error| {
                if error.is_connect() {
                    let failure = read_error(error);
                    if let Some(reference) = reference {
                        failure.with_reference(reference)
                    } else {
                        failure
                    }
                } else {
                    response_error(
                        reference,
                        ErrorKind::ConnectionFailed,
                        "gateway response unavailable",
                    )
                }
            })?;
        let status = response.status();
        if status.is_server_error()
            || status.is_redirection()
            || status == reqwest::StatusCode::REQUEST_TIMEOUT
        {
            return Err(response_error(
                reference,
                ErrorKind::ConnectionFailed,
                format!("gateway returned HTTP {status}"),
            ));
        }
        if !status.is_success() {
            let error = gateway_http_error(response, ErrorKind::BusinessRejected).await;
            return Err(if let Some(reference) = reference {
                error.with_reference(reference)
            } else {
                error
            });
        }
        response.json().await.map_err(|_| {
            response_error(
                reference,
                ErrorKind::DecodeFailed,
                "invalid gateway response JSON",
            )
        })
    }
}

fn response_error(reference: Option<&str>, kind: ErrorKind, message: impl Into<String>) -> Error {
    match reference {
        Some(reference) => {
            Error::new(ErrorKind::SubmissionUnknown, message).with_reference(reference)
        }
        None => Error::new(kind, message),
    }
}
