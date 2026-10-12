//! Crate-wide error type. Commands convert `Error` into the serializable `CmdError`.
use serde::Serialize;
use specta::Type;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("gmail api error {status}: {message}")]
    Api { status: u16, message: String },
    /// `history.list` returned 404 (startHistoryId too old).
    #[error("history id expired")]
    HistoryExpired,
    /// Refresh token revoked/expired (`invalid_grant`). Holds the account id.
    #[error("re-login required for account {0}")]
    NeedsReauth(String),
    #[error("OAuth client credentials are not registered")]
    NoClientCredentials,
    #[error("rate limited")]
    RateLimited,
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("keychain error: {0}")]
    Keyring(String),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid input: {0}")]
    Invalid(String),
    #[error("cancelled")]
    Cancelled,
    #[error("{0}")]
    Other(String),
}

impl From<keyring::Error> for Error {
    fn from(e: keyring::Error) -> Self {
        Error::Keyring(e.to_string())
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Error payload returned to the frontend from every command.
#[derive(Debug, Clone, Serialize, Type)]
pub struct CmdError {
    /// Machine readable kind: "db" | "http" | "api" | "history_expired" | "needs_reauth" |
    /// "no_client" | "rate_limited" | "io" | "keyring" | "json" | "not_found" | "invalid" |
    /// "cancelled" | "other"
    pub kind: String,
    pub message: String,
}

impl From<Error> for CmdError {
    fn from(e: Error) -> Self {
        let kind = match &e {
            Error::Db(_) => "db",
            Error::Http(_) => "http",
            Error::Api { .. } => "api",
            Error::HistoryExpired => "history_expired",
            Error::NeedsReauth(_) => "needs_reauth",
            Error::NoClientCredentials => "no_client",
            Error::RateLimited => "rate_limited",
            Error::Io(_) => "io",
            Error::Keyring(_) => "keyring",
            Error::Json(_) => "json",
            Error::NotFound(_) => "not_found",
            Error::Invalid(_) => "invalid",
            Error::Cancelled => "cancelled",
            Error::Other(_) => "other",
        };
        CmdError { kind: kind.into(), message: e.to_string() }
    }
}

pub type CmdResult<T> = std::result::Result<T, CmdError>;
