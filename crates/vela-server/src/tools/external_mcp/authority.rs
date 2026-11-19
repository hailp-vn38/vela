//! The authorization seam for one admitted External Tool Call.

use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::OwnedRwLockReadGuard;
use tokio_util::sync::CancellationToken;

/// Publication remains held only until the outbound operation has been polled once.
pub(crate) struct AuthorityPermit {
    _publication: OwnedRwLockReadGuard<()>,
}

impl AuthorityPermit {
    pub(crate) fn new(publication: OwnedRwLockReadGuard<()>) -> Self {
        Self {
            _publication: publication,
        }
    }
}

/// Authorizes the start of one External Tool Call without exposing the database to the protocol
/// client. Implementations hold publication coordination in the returned permit until the
/// request's first poll.
#[async_trait]
pub(crate) trait ToolAuthority: Send + Sync {
    async fn begin(&self, server_key: &str, original_name: &str) -> Option<AuthorityPermit>;

    fn close_token(&self) -> Arc<CancellationToken>;
}

#[async_trait]
impl ToolAuthority for crate::database::tool_security::ExternalToolGuard {
    async fn begin(&self, server_key: &str, original_name: &str) -> Option<AuthorityPermit> {
        if self.close.is_cancelled() {
            return None;
        }
        let publication = Arc::clone(&self.database.tool_security.publication)
            .read_owned()
            .await;
        self.allows(server_key, original_name)
            .await
            .then(|| AuthorityPermit::new(publication))
    }

    fn close_token(&self) -> Arc<CancellationToken> {
        Arc::clone(&self.close)
    }
}
