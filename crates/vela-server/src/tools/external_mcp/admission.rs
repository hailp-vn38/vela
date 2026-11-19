//! Fail-soft admission of an External MCP snapshot into one voice session.

use std::sync::Arc;

use crate::{
    database::{Database, secrets::SecretResolver},
    tools::external_mcp::{
        ExternalMcpExclusionReason, ExternalMcpManager, SessionExternalMcp, ToolAuthority,
    },
};

/// Resolves and reviews the External MCP catalog for one Agent admission.
///
/// This service owns the database-side rules that turn discovery into an admitted session
/// snapshot. It does not own WebSocket timing; AppState measures that application phase around
/// [`ExternalMcpAdmission::admit`].
#[derive(Clone)]
pub struct ExternalMcpAdmission {
    database: Database,
    manager: Arc<ExternalMcpManager>,
    secrets: Arc<dyn SecretResolver>,
}

impl ExternalMcpAdmission {
    pub fn new(
        database: Database,
        manager: Arc<ExternalMcpManager>,
        secrets: Arc<dyn SecretResolver>,
    ) -> Self {
        Self {
            database,
            manager,
            secrets,
        }
    }

    /// Returns a fresh, reviewed snapshot. Database-side failures admit a session with no
    /// External MCP tools and emit one bounded degradation reason.
    pub async fn admit(&self, agent_id: i64) -> SessionExternalMcp {
        let servers = match self.database.agent_mcp_servers(agent_id).await {
            Ok(servers) => servers,
            Err(_) => {
                log_degraded("bindings_unavailable");
                return SessionExternalMcp::default();
            }
        };

        let crate::tools::external_mcp::ExternalMcpSnapshot {
            servers: mut resolved,
            exclusions,
        } = self
            .manager
            .resolve_snapshot(&servers, self.secrets.as_ref())
            .await;

        for excluded in exclusions {
            if !matches!(
                excluded.reason,
                ExternalMcpExclusionReason::CatalogRejected
                    | ExternalMcpExclusionReason::ToolNameCollision
                    | ExternalMcpExclusionReason::ToolsListInvalid
            ) {
                continue;
            }
            if let Some(source) = servers
                .iter()
                .find(|source| source.key == excluded.server_key)
                && self
                    .database
                    .block_external_observation(source.id)
                    .await
                    .is_err()
            {
                log_degraded("observation_block_failed");
                return SessionExternalMcp::default();
            }
        }

        let guard = match self
            .database
            .review_external_catalog(agent_id, &servers, &mut resolved)
            .await
        {
            Ok(guard) => guard,
            Err(_) => {
                log_degraded("catalog_review_failed");
                return SessionExternalMcp::default();
            }
        };
        let authority: Arc<dyn ToolAuthority> = Arc::new(guard);
        SessionExternalMcp::new(resolved, authority)
    }
}

fn log_degraded(reason: &'static str) {
    tracing::warn!(
        event = "external_mcp_admission_degraded",
        reason,
        "External MCP admission is continuing without its catalog"
    );
}
