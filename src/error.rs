use serde::Serialize;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ErrorKind {
    InvalidInput,
    MissingConfiguration,
    UnsupportedNetwork,
    NetworkMismatch,
    ConnectionFailed,
    BusinessRejected,
    RpcRejected,
    SigningFailed,
    DecodeFailed,
    SubmissionUnknown,
}

#[derive(Debug, Clone, thiserror::Error, Serialize)]
#[error("{message}")]
#[non_exhaustive]
pub struct Error {
    pub kind: ErrorKind,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// HTTP response status, when available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u16>,
    /// ValueChain JSON-RPC error code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rpc_code: Option<i64>,
    /// Hex-encoded revert bytes returned by the EVM.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revert_data: Option<String>,
    /// Gateway-advertised delay in seconds, when a rate-limit response provides one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_seconds: Option<u64>,
}

impl Error {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            reference: None,
            http_status: None,
            rpc_code: None,
            revert_data: None,
            retry_after_seconds: None,
        }
    }

    pub fn with_http_status(mut self, status: u16) -> Self {
        self.http_status = Some(status);
        self
    }

    pub fn with_reference(mut self, reference: impl Into<String>) -> Self {
        self.reference = Some(reference.into());
        self
    }
}
