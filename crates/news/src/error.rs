use thiserror::Error;

#[derive(Debug, Error)]
pub enum NewsError {
    #[error("news database error: {0}")]
    Store(#[from] rusqlite::Error),
    #[error("news database path error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid URL")]
    InvalidUrl,
    #[error("URL resolves to a private or local address")]
    BlockedAddress,
    #[error("feed is not valid RSS or Atom XML")]
    InvalidFeed,
    #[error("feed request failed: {0}")]
    Feed(String),
    #[error("feed returned HTTP status {0}")]
    FeedStatus(u16),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("conflict: {0}")]
    Conflict(String),
    #[error("news database schema version {0} is newer than this build")]
    SchemaVersion(i64),
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum PageError {
    #[error("page returned HTTP status {0}")]
    Status(u16),
    #[error("page was blocked")]
    Blocked,
    #[error("page source capability is not supported")]
    Unsupported,
    /// The page source itself cannot serve pages now; says nothing about this page.
    #[error("page source is not available: {0}")]
    Unavailable(String),
    #[error("page has no text")]
    Empty,
    #[error("page timed out")]
    Timeout,
    #[error("page source failed: {0}")]
    Failed(String),
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("LLM request failed: {0}")]
pub struct LlmError(pub String);
