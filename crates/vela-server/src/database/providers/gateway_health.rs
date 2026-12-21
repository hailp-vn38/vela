//! Provider Health reads for `llm_gateway_models`: every row, and the stored refs that name a
//! Gateway Model (enabled Template bindings, server defaults and Background settings).

use crate::database::{Database, DatabaseError, map_sqlx_error};

/// One `llm_gateway_models` row: its key (the model ref without `@account`) and its switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HealthGatewayRow {
    pub model_key: String,
    pub enabled: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct GatewayHealthCatalog {
    pub rows: Vec<HealthGatewayRow>,
    /// Stored refs as written: bare for a Template or server default, `gateway:`-prefixed or bare
    /// for Background settings, and possibly with an `@account` suffix.
    pub used_refs: Vec<String>,
}

impl Database {
    /// One bounded read of the Gateway Model rows and of the refs that stored settings use.
    pub(crate) async fn gateway_health_catalog(
        &self,
    ) -> Result<GatewayHealthCatalog, DatabaseError> {
        let rows = sqlx::query_as::<_, (String, i64)>(
            "SELECT model_ref, enabled FROM llm_gateway_models ORDER BY model_ref",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx_error)?;
        let used_refs = sqlx::query_scalar::<_, String>(
            "SELECT used.ref FROM (
                 SELECT b.gateway_model_ref AS ref
                 FROM template_provider_bindings b
                 JOIN agent_templates t ON t.id = b.template_id AND t.enabled = 1
                 JOIN agent_template_assignments assignment ON assignment.template_id = t.id AND assignment.enabled = 1
                 JOIN agents a ON a.id = assignment.agent_id AND a.enabled = 1
                 WHERE b.provider_source = 'gateway'
                 UNION
                 SELECT gateway_model_ref FROM server_provider_defaults WHERE provider_source = 'gateway'
                 UNION
                 SELECT orchestrator_llm_provider FROM background_settings
                 WHERE singleton = 1 AND enabled = 1
                 UNION
                 SELECT worker_llm_provider FROM background_settings
                 WHERE singleton = 1 AND enabled = 1
             ) AS used WHERE used.ref IS NOT NULL",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx_error)?;
        Ok(GatewayHealthCatalog {
            rows: rows
                .into_iter()
                .map(|(model_key, enabled)| HealthGatewayRow {
                    model_key,
                    enabled: enabled == 1,
                })
                .collect(),
            used_refs,
        })
    }
}
