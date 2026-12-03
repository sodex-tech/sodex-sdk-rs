use crate::{Error, ErrorKind, Result};

use reqwest::Client;
use std::time::Duration;
#[cfg(feature = "http")]
use url::Url;

#[cfg(feature = "http")]
mod gateway;

#[cfg(feature = "http")]
pub(crate) use gateway::Gateway;

pub fn client() -> Result<Client> {
    Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()
        .map_err(|_| {
            Error::new(
                ErrorKind::MissingConfiguration,
                "cannot initialize HTTP client",
            )
        })
}

#[cfg(feature = "http")]
pub fn route(base: &Url, segments: &[&str]) -> Result<Url> {
    let mut url = base.clone();
    let mut path = url.path_segments_mut().expect("validated HTTP URL");
    path.pop_if_empty();
    for segment in segments {
        if segment.is_empty() || matches!(*segment, "." | "..") {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "invalid path parameter",
            ));
        }
        path.push(segment);
    }
    drop(path);
    Ok(url)
}

#[cfg(feature = "http")]
pub fn read_error(error: reqwest::Error) -> Error {
    let message = if error.is_timeout() {
        "request timed out"
    } else {
        "request transport failed"
    };
    Error::new(ErrorKind::ConnectionFailed, message)
}

#[cfg(feature = "http")]
pub(crate) async fn gateway_http_error(
    response: reqwest::Response,
    kind: ErrorKind,
    max_bytes: usize,
) -> Error {
    gateway_http_error_body(response, kind, max_bytes).await.0
}

#[cfg(feature = "http")]
async fn gateway_http_error_body(
    response: reqwest::Response,
    kind: ErrorKind,
    max_bytes: usize,
) -> (Error, Option<serde_json::Value>) {
    let status = response.status();
    let mut error = Error::new(kind, format!("gateway returned HTTP {status}"))
        .with_http_status(status.as_u16());
    if !status.is_client_error() {
        return (error, None);
    }
    error.retry_after_seconds = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|header| header.to_str().ok())
        .and_then(|seconds| seconds.parse().ok());
    let body = read_json_bounded(response, max_bytes.min(64 * 1024), None)
        .await
        .ok();
    if let Some(body) = &body {
        if let Some(detail) = ["error", "msg", "message"].iter().find_map(|key| {
            body.get(key)
                .and_then(serde_json::Value::as_str)
                .filter(|message| !message.trim().is_empty())
        }) {
            error.message.push_str(": ");
            error.message.push_str(detail);
        }
        error.retry_after_seconds = body["data"]["retryAfter"]
            .as_u64()
            .or(error.retry_after_seconds);
    }
    (error, body)
}

#[cfg(feature = "http")]
pub(crate) fn decode_data<T: serde::de::DeserializeOwned>(data: serde_json::Value) -> Result<T> {
    serde_json::from_value(data).map_err(|error| {
        Error::new(
            ErrorKind::DecodeFailed,
            format!("invalid response data: {error}"),
        )
    })
}

#[cfg(feature = "http")]
pub(crate) async fn read_json_bounded(
    mut response: reqwest::Response,
    max_bytes: usize,
    reference: Option<&str>,
) -> Result<serde_json::Value> {
    let too_large = || {
        response_error(
            reference,
            ErrorKind::DecodeFailed,
            "response exceeds configured byte limit",
        )
    };
    if response
        .content_length()
        .is_some_and(|len| len > max_bytes as u64)
    {
        return Err(too_large());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| {
        response_error(
            reference,
            ErrorKind::DecodeFailed,
            "cannot read response body",
        )
    })? {
        if chunk.len() > max_bytes - body.len() {
            return Err(too_large());
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body)
        .map_err(|_| response_error(reference, ErrorKind::DecodeFailed, "invalid response JSON"))
}

#[cfg(feature = "http")]
fn response_error(reference: Option<&str>, kind: ErrorKind, message: impl Into<String>) -> Error {
    match reference {
        Some(reference) => {
            Error::new(ErrorKind::SubmissionUnknown, message).with_reference(reference)
        }
        None => Error::new(kind, message),
    }
}
