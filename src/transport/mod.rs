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
pub(crate) async fn gateway_http_error(response: reqwest::Response, kind: ErrorKind) -> Error {
    let status = response.status();
    let mut error = Error::new(kind, format!("gateway returned HTTP {status}"));
    if status != reqwest::StatusCode::TOO_MANY_REQUESTS {
        return error;
    }
    error.retry_after_seconds = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|header| header.to_str().ok())
        .and_then(|seconds| seconds.parse().ok());
    if let Ok(body) = response.json::<serde_json::Value>().await {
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
    error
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
