use super::{
    TradingClient,
    receipts::{Submission, decode_submission},
};

use crate::{
    Address, Error, ErrorKind, Market, Result,
    trading::{
        actions::{
            authorization::{Authorization, RegisterKey, validate_key_name},
            kind::ActionKind,
            orders::validation::invalid,
        },
        signing::{Nonce, PreparedAction, Signer},
    },
    transport,
};

use reqwest::{StatusCode, header};
use serde_json::Value;
use std::fmt::Write as _;

impl TradingClient {
    /// Submit exactly one request using the prepared body. Configure injected HTTP clients without write retries or redirects.
    pub async fn submit(
        &self,
        action: &PreparedAction,
        signer: &impl Signer,
        api_key_name: Option<&str>,
    ) -> Result<Submission> {
        let nonce = Nonce::for_signer(signer.address()).next()?;
        self.submit_with_nonce(action, signer, api_key_name, nonce)
            .await
    }

    /// Submit using a millisecond nonce reserved by the caller for this signing address.
    /// Use the same external allocator for all writers sharing this signer.
    pub async fn submit_with_nonce(
        &self,
        action: &PreparedAction,
        signer: &impl Signer,
        api_key_name: Option<&str>,
        nonce: u64,
    ) -> Result<Submission> {
        if self.config().network() != action.network() {
            return Err(Error::new(
                ErrorKind::NetworkMismatch,
                "prepared action belongs to a different network",
            ));
        }
        if let Some(name) = api_key_name {
            validate_key_name(name)?;
            if matches!(action.kind(), ActionKind::RevokeApiKey) {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    "revocation requires the master wallet",
                ));
            }
        }
        let (method, route) = action.kind().route();
        let url = transport::route(&self.config().trading(action.market()), route)?;
        let signature = action.sign(signer, nonce).await?;
        let reference = action.reference();
        let unknown =
            |message| Error::new(ErrorKind::SubmissionUnknown, message).with_reference(reference);
        let mut request = self
            .http
            .request(method, url)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json")
            .header("X-API-Nonce", nonce)
            .header("X-API-Sign", signature)
            .body(action.body().to_owned());
        if let Some(name) = api_key_name {
            request = request.header("X-API-Key", name);
        }
        let response = request.send().await.map_err(|error| {
            if error.is_connect() {
                transport::read_error(error).with_reference(reference)
            } else {
                unknown("submission response unavailable; look up the original reference")
            }
        })?;
        let status = response.status();
        if status.is_server_error()
            || status.is_redirection()
            || status == StatusCode::REQUEST_TIMEOUT
        {
            return Err(
                unknown("gateway returned an indeterminate submission result")
                    .with_http_status(status.as_u16()),
            );
        }
        if !status.is_success() {
            return Err(transport::gateway_http_error(
                response,
                ErrorKind::BusinessRejected,
                self.config.max_response_bytes(),
            )
            .await
            .with_reference(reference));
        }
        let result = transport::read_json_bounded(
            response,
            self.config.max_response_bytes(),
            Some(reference),
        )
        .await?;
        decode_submission(action, result)
    }
}

impl TradingClient {
    pub async fn authorize(
        &self,
        owner: Address,
        authorization: &Authorization,
        signer: &impl Signer,
    ) -> Result<Submission> {
        let nonce = Nonce::for_signer(owner).next()?;
        self.authorize_with_nonce(owner, authorization, signer, nonce)
            .await
    }

    /// Submit an owner authorization using an externally reserved millisecond nonce.
    pub async fn authorize_with_nonce(
        &self,
        owner: Address,
        authorization: &Authorization,
        signer: &impl Signer,
        nonce: u64,
    ) -> Result<Submission> {
        self.submit_authorization(owner, authorization, signer, nonce, None)
            .await
    }

    /// Register an owner-signed API key through a single market's account endpoint.
    pub async fn register_api_key(
        &self,
        owner: Address,
        market: Market,
        key: &RegisterKey,
        signer: &impl Signer,
    ) -> Result<Submission> {
        let nonce = Nonce::for_signer(owner).next()?;
        self.register_api_key_with_nonce(owner, market, key, signer, nonce)
            .await
    }

    /// Register an API key using a millisecond nonce reserved for the owner's signing address.
    pub async fn register_api_key_with_nonce(
        &self,
        owner: Address,
        market: Market,
        key: &RegisterKey,
        signer: &impl Signer,
        nonce: u64,
    ) -> Result<Submission> {
        self.submit_authorization(
            owner,
            &Authorization::Register(key.clone()),
            signer,
            nonce,
            Some(market),
        )
        .await
    }

    async fn submit_authorization(
        &self,
        owner: Address,
        authorization: &Authorization,
        signer: &impl Signer,
        nonce: u64,
        market: Option<Market>,
    ) -> Result<Submission> {
        use crate::transport::Gateway;
        if signer.address() != owner {
            return Err(invalid("authorization requires the account owner's wallet"));
        }
        let network = self.config().network();
        let chain = network.chain_id();
        let body = authorization.body()?;
        let signature = authorization.sign(network, chain, nonce, signer).await?;
        let path = match authorization {
            Authorization::Register(_) => "api-keys",
            Authorization::Builder { .. } => "builders",
        };
        let owner = owner.to_string();
        let gateway = Gateway::with_client(self.config().clone(), self.http.clone());
        let (request, reference) = if let Some(market) = market {
            (
                gateway.post(&["api", "v1", market.name(), "accounts", "api-keys"], &body)?,
                format!(
                    "{owner}:{}:{}:{nonce}",
                    market.name(),
                    authorization.action_name()
                ),
            )
        } else {
            (
                gateway.post(&["api", "v1", "user", &owner, path], &body)?,
                format!("{owner}:{}:{nonce}", authorization.action_name()),
            )
        };
        let request = request
            .header("X-API-Chain", chain)
            .header("X-API-Nonce", nonce)
            .header("X-API-Sign", signature);
        let add_context = |error| authorization_error(error, market);
        let envelope = gateway
            .envelope_with_http_error(request, Some(&reference), |error, body| {
                let middleware_limit = body.is_some_and(|body| {
                    body["code"].as_i64() == Some(429)
                        && body["error"].as_str() == Some("Rate limit exceeded")
                });
                let unknown = if market.is_some() {
                    match error.http_status {
                        Some(429) => !middleware_limit,
                        _ => body.is_none_or(|body| {
                            !body["code"].as_i64().is_some_and(|code| code != 0)
                                || registration_indeterminate(body)
                        }),
                    }
                } else {
                    (error.http_status == Some(429) && !middleware_limit)
                        || body.is_none_or(|body| !body.is_object() || mentions_market(body))
                };
                if unknown {
                    error.kind = ErrorKind::SubmissionUnknown;
                }
            })
            .await
            .map_err(|mut error| {
                if market.is_some() && error.kind == ErrorKind::ConnectionFailed {
                    error.kind = ErrorKind::SubmissionUnknown;
                }
                add_context(error)
            })?;
        // Only a request-wide preflight rejection rules out partial execution across two markets.
        let preflight = market.is_none()
            && envelope["code"].as_i64() == Some(-1)
            && envelope["data"].is_null()
            && envelope["error"]
                .as_str()
                .is_some_and(pre_dispatch_validation);
        let indeterminate = market.is_some() && registration_indeterminate(&envelope);
        let contradictory_success = market.is_some() && !envelope["error"].is_null();
        let data = Gateway::decode_envelope_with(envelope, Some(&reference), |_, _| indeterminate)
            .map_err(|mut error| {
                if market.is_none() && !preflight {
                    error.kind = ErrorKind::SubmissionUnknown;
                }
                add_context(error)
            })?;
        // Single-market registration has an empty success envelope in both gateways.
        if contradictory_success
            || (!data.is_null()
                && (market.is_some() || !data.is_object() || authorization_failure(&data)))
        {
            return Err(add_context(
                Error::new(
                    ErrorKind::SubmissionUnknown,
                    "contradictory authorization result",
                )
                .with_reference(reference),
            ));
        }
        Ok(Submission {
            status: "submitted",
            reference,
            data,
            items: Vec::new(),
        })
    }
}

fn registration_indeterminate(envelope: &Value) -> bool {
    if !envelope["data"].is_null()
        || matches!(envelope["code"].as_i64(), Some(408 | 429 | 500..=599))
    {
        return true;
    }
    let Some(message) = envelope["error"]
        .as_str()
        .filter(|text| !text.trim().is_empty())
    else {
        return true;
    };
    // Gateway and RPC failures carry these diagnostics when the engine's outcome is unavailable.
    let message = message.to_ascii_lowercase();
    message.starts_with("internal server error:")
        || message.starts_with("service unavailable")
        || message.starts_with("gateway timeout")
        || message.starts_with("engine unavailable")
        || message.contains("deadline exceeded")
        || message.ends_with("timed out")
}

fn pre_dispatch_validation(message: &str) -> bool {
    if matches!(
        message,
        "expiresAt is invalid"
            | "permissions is invalid"
            | "publicKey is invalid"
            | "user not found"
            | "spot builder account not found"
            | "perps builder USDC balance is insufficient"
    ) {
        return true;
    }
    let message = message.to_ascii_lowercase();
    if [
        "spot:",
        "perps:",
        "engine",
        "internal",
        "unavailable",
        "timeout",
        "timed out",
        "deadline exceeded",
        "connection",
        "rpc error",
        "backpressure",
        "too many requests",
    ]
    .iter()
    .any(|marker| message.contains(marker))
    {
        return false;
    }
    message.starts_with("invalid parameter:")
        || [
            "x-api-nonce",
            "x-api-sign",
            "x-api-chain",
            "invalid request",
            "invalid account",
            "invalid signature",
            "invalid nonce",
            "unauthorized",
        ]
        .iter()
        .any(|prefix| {
            message
                .strip_prefix(prefix)
                .is_some_and(|suffix| suffix.is_empty() || suffix.starts_with([' ', ':']))
        })
}

fn mentions_market(value: &Value) -> bool {
    match value {
        Value::Object(fields) => fields
            .iter()
            .any(|(key, v)| matches!(key.as_str(), "spot" | "perps") || mentions_market(v)),
        Value::Array(values) => values.iter().any(mentions_market),
        Value::String(message) => {
            let message = message.to_ascii_lowercase();
            message.contains("spot:") || message.contains("perps:")
        }
        _ => false,
    }
}

fn authorization_failure(data: &Value) -> bool {
    !data["error"].is_null()
        || !data["failed"].is_null()
        || data.get("success").and_then(Value::as_bool) == Some(false)
        || matches!(
            data["status"].as_str(),
            Some("failed" | "rejected" | "error")
        )
        || data.get("code").is_some_and(|v| v.as_i64() != Some(0))
        || ["spot", "perps"]
            .iter()
            .filter_map(|market| data.get(market))
            .any(|v| {
                v.as_bool() == Some(false)
                    || matches!(v.as_str(), Some("failed" | "error" | "rejected"))
                    || authorization_failure(v)
            })
}

fn authorization_error(mut error: Error, market: Option<Market>) -> Error {
    if error.kind == ErrorKind::SubmissionUnknown {
        if let Some(market) = market {
            write!(error.message, "; check {} authorization", market.name())
                .expect("writing to a String is infallible");
        } else {
            error
                .message
                .push_str("; check both Spot and Perps authorizations");
        }
    }
    error
}
