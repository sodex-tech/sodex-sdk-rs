use super::{
    client, gateway_http_error_body, read_error, read_json_bounded, response_error, route,
};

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
        Self::decode_envelope_with(envelope, reference, |_, _| false)
    }

    pub(crate) fn decode_envelope_with(
        mut envelope: Value,
        reference: Option<&str>,
        indeterminate: impl FnOnce(i64, &str) -> bool,
    ) -> Result<Value> {
        match envelope["code"].as_i64() {
            Some(0) => Ok(envelope
                .get_mut("data")
                .map(Value::take)
                .unwrap_or(Value::Null)),
            Some(code) => {
                let message = envelope["error"]
                    .as_str()
                    .unwrap_or("service rejected request");
                if message.starts_with("internal server error:") || indeterminate(code, message) {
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
        self.envelope_with_http_error(request, reference, |_, _| {})
            .await
    }

    pub(crate) async fn envelope_with_http_error(
        &self,
        request: RequestBuilder,
        reference: Option<&str>,
        classify: impl FnOnce(&mut Error, Option<&Value>),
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
            )
            .with_http_status(status.as_u16()));
        }
        if !status.is_success() {
            let (mut error, body) = gateway_http_error_body(
                response,
                ErrorKind::BusinessRejected,
                self.config.max_response_bytes(),
            )
            .await;
            classify(&mut error, body.as_ref());
            return Err(if let Some(reference) = reference {
                error.with_reference(reference)
            } else {
                error
            });
        }
        read_json_bounded(response, self.config.max_response_bytes(), reference).await
    }
}
