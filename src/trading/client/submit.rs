use super::{
    TradingClient,
    receipts::{Submission, decode_submission},
};

use crate::trading::{
    actions::{authorization::validate_key_name, kind::ActionKind},
    signing::{Nonce, PreparedAction, Signer},
};
use crate::{
    Address,
    trading::actions::{authorization::Authorization, orders::validation::invalid},
};
use crate::{Error, ErrorKind, Result, transport};

use reqwest::{StatusCode, header};
use serde_json::{Value, json};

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
    ) -> Result<Value> {
        let nonce = crate::trading::signing::Nonce::for_signer(owner).next()?;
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
    ) -> Result<Value> {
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
        let request = gateway
            .post(&["api", "v1", "user", &owner, path], &body)?
            .header("X-API-Chain", chain)
            .header("X-API-Nonce", nonce)
            .header("X-API-Sign", signature);
        let reference = format!("{owner}:{}:{nonce}", authorization.action_name());
        let envelope = gateway
            .envelope_with_http_error(request, Some(&reference), |error, body| {
                let middleware_limit = body.is_some_and(|body| {
                    body["code"].as_i64() == Some(429)
                        && body["error"].as_str() == Some("Rate limit exceeded")
                });
                if (error.http_status == Some(429) && !middleware_limit)
                    || body.is_none_or(|body| !body.is_object() || mentions_market(body))
                {
                    error.kind = ErrorKind::SubmissionUnknown;
                }
            })
            .await
            .map_err(authorization_error)?;
        // Only an explicit request-wide preflight rejection rules out partial execution.
        let preflight = envelope["code"].as_i64() == Some(-1)
            && envelope["data"].is_null()
            && envelope["error"]
                .as_str()
                .is_some_and(pre_dispatch_validation);
        let data = Gateway::decode_envelope(envelope, Some(&reference)).map_err(|mut error| {
            if !preflight {
                error.kind = ErrorKind::SubmissionUnknown;
            }
            authorization_error(error)
        })?;
        if !data.is_null() && (!data.is_object() || authorization_failure(&data)) {
            return Err(authorization_error(
                Error::new(
                    ErrorKind::SubmissionUnknown,
                    "contradictory authorization result",
                )
                .with_reference(reference),
            ));
        }
        Ok(json!({"status":"submitted","reference":reference}))
    }
}

fn pre_dispatch_validation(message: &str) -> bool {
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

fn authorization_error(mut error: Error) -> Error {
    if error.kind == ErrorKind::SubmissionUnknown {
        error
            .message
            .push_str("; check both Spot and Perps authorizations");
    }
    error
}
