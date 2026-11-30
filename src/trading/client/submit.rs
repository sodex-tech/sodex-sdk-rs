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
            if action.kind() == ActionKind::RevokeApiKey {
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
            return Err(unknown(
                "gateway returned an indeterminate submission result",
            ));
        }
        if !status.is_success() {
            return Err(
                transport::gateway_http_error(response, ErrorKind::BusinessRejected)
                    .await
                    .with_reference(reference),
            );
        }
        let result: Value = response
            .json()
            .await
            .map_err(|_| unknown("cannot decode the submission response"))?;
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
        // After this rate-limit response, check Spot and Perps authorizations before retrying.
        let envelope = gateway
            .envelope(request, Some(&reference))
            .await
            .map_err(|mut error| {
                if error.kind == ErrorKind::BusinessRejected
                    && error
                        .message
                        .ends_with(": Too many requests. Please try again later.")
                {
                    error.kind = ErrorKind::SubmissionUnknown;
                    error
                        .message
                        .push_str("; check both Spot and Perps authorizations");
                }
                error
            })?;
        if envelope["code"].as_i64().is_some_and(|code| code != 0)
            && let Some(message) = envelope["error"].as_str()
            && (message.starts_with("spot: ") || message.starts_with("perps: "))
        {
            return Err(Error::new(
                ErrorKind::SubmissionUnknown,
                format!("{message}; check both Spot and Perps authorizations"),
            )
            .with_reference(reference));
        }
        Gateway::decode_envelope(envelope, Some(&reference))?;
        Ok(json!({"status":"submitted","reference":reference}))
    }
}
