use crate::vault::Revision;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum WikiError {
    #[error("Document not found: {0}")]
    NotFound(String),
    #[error("Invalid document path: {0}")]
    InvalidPath(String),
    #[error("Document already exists: {0}")]
    AlreadyExists(String),
    #[error("Document changed since it was read")]
    Conflict { current: Revision },
    #[error("This process does not hold the vault write lock")]
    ReadOnly,
    #[error("I/O error: {0}")]
    Io(String),
    #[error("Index error: {0}")]
    Index(String),
    #[error("Embedding error: {0}")]
    Embed(String),
}

impl From<rusqlite::Error> for WikiError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Index(error.to_string())
    }
}

impl From<crate::EmbedError> for WikiError {
    fn from(error: crate::EmbedError) -> Self {
        Self::Embed(error.to_string())
    }
}

impl WikiError {
    pub(crate) fn io(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}
