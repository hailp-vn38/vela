//! Server provider defaults chosen on the Admin web (ADR 0171): one row per provider type.

use crate::{
    database::{Database, DatabaseError, map_sqlx_error, writes::WriteError},
    providers::config_catalog::ProviderRef,
};

/// Provider types that have a server default.
pub(crate) const DEFAULT_TYPES: [&str; 4] = ["vad", "asr", "llm", "tts"];

/// The stored default as the same source-qualified reference a Template binding uses: a database
/// provider key, `config:<type>:<key>` or `gateway:<model ref>`.
pub(crate) const REFERENCE_SQL: &str = "CASE WHEN d.provider_source='config' THEN 'config:'||d.provider_type||':'||d.config_provider_key WHEN d.provider_source='gateway' THEN 'gateway:'||d.config_provider_key ELSE p.key END";

impl Database {
    /// `(provider type, reference)` for every type that has a default stored.
    pub(crate) async fn server_provider_defaults(
        &self,
    ) -> Result<Vec<(String, String)>, DatabaseError> {
        sqlx::query_as(&format!(
            "SELECT d.provider_type, {REFERENCE_SQL} FROM server_provider_defaults d \
             LEFT JOIN providers p ON d.provider_source='database' AND p.id=d.provider_id \
             ORDER BY d.provider_type"
        ))
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx_error)
    }

    /// Stores `reference` as the default of `provider_type`, checked exactly like a Template
    /// binding: an enabled database provider of that type, a config instance key, or a served
    /// Gateway Model for `llm`.
    pub(crate) async fn set_server_provider_default(
        &self,
        provider_type: &str,
        reference: &ProviderRef,
    ) -> Result<(), WriteError> {
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|_| WriteError::Unavailable)?;
        let (source, provider_id, config_key) =
            crate::database::templates::binding_source(&mut tx, provider_type, reference).await?;
        sqlx::query(
            "INSERT INTO server_provider_defaults \
             (provider_type,provider_source,provider_id,config_provider_key,updated_at) \
             VALUES (?,?,?,?,?) \
             ON CONFLICT(provider_type) DO UPDATE SET provider_source=excluded.provider_source, \
             provider_id=excluded.provider_id, config_provider_key=excluded.config_provider_key, \
             updated_at=excluded.updated_at",
        )
        .bind(provider_type)
        .bind(source)
        .bind(provider_id)
        .bind(config_key)
        .bind(crate::database::unix_seconds().unwrap_or_default())
        .execute(&mut *tx)
        .await
        .map_err(WriteError::Sql)?;
        tx.commit().await.map_err(|_| WriteError::Unavailable)
    }

    /// Removes the stored default, so the type falls back to the config file's default.
    pub(crate) async fn clear_server_provider_default(
        &self,
        provider_type: &str,
    ) -> Result<(), DatabaseError> {
        sqlx::query("DELETE FROM server_provider_defaults WHERE provider_type=?")
            .bind(provider_type)
            .execute(&self.pool)
            .await
            .map(|_| ())
            .map_err(map_sqlx_error)
    }

    /// Whether the database provider `key` is a server default; such a provider cannot be
    /// disabled.
    pub(crate) async fn is_server_default_provider(
        &self,
        key: &str,
    ) -> Result<bool, DatabaseError> {
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM server_provider_defaults d JOIN providers p \
             ON d.provider_source='database' AND p.id=d.provider_id WHERE p.key=?)",
        )
        .bind(key)
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx_error)
    }
}

/// The stored defaults as admission bindings, read inside the admission transaction. A database
/// default carries its snapshot (None when its persisted config is invalid, so admission refuses
/// it); config and Gateway defaults carry none here, as Template bindings do.
pub(crate) async fn admitted_server_defaults(
    transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
) -> Result<Vec<crate::database::admission::AdmittedProviderBinding>, sqlx::Error> {
    let rows: Vec<(
        String,
        String,
        i64,
        i64,
        String,
        String,
        i64,
        Option<String>,
    )> = sqlx::query_as(&format!(
        "SELECT d.provider_type, {REFERENCE_SQL}, coalesce(p.id,0), \
             CASE WHEN d.provider_source='database' THEN p.enabled ELSE 1 END, \
             coalesce(p.adapter,''), coalesce(p.config_json,''), coalesce(p.revision,1), \
             p.credential_json \
             FROM server_provider_defaults d \
             LEFT JOIN providers p ON d.provider_source='database' AND p.id=d.provider_id \
             WHERE length(CAST(coalesce(p.config_json,'') AS BLOB))<=65536 \
             ORDER BY d.provider_type"
    ))
    .fetch_all(&mut **transaction)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(
                provider_type,
                provider_key,
                id,
                enabled,
                adapter,
                config_json,
                revision,
                credential,
            )| {
                let gateway =
                    provider_key.starts_with(crate::providers::gateway_model::GATEWAY_PREFIX);
                let snapshot = (id > 0)
                    .then(|| {
                        database_snapshot(
                            id,
                            &provider_key,
                            &provider_type,
                            adapter,
                            &config_json,
                            revision,
                            credential.as_deref(),
                        )
                    })
                    .flatten();
                crate::database::admission::AdmittedProviderBinding {
                    provider_enabled: !gateway && enabled == 1,
                    provider_type,
                    provider_key,
                    snapshot,
                }
            },
        )
        .collect())
}

fn database_snapshot(
    id: i64,
    key: &str,
    kind: &str,
    adapter: String,
    config_json: &str,
    revision: i64,
    credential: Option<&str>,
) -> Option<std::sync::Arc<crate::database::DesiredProvider>> {
    let secret_ref = crate::database::credentials::reference(
        &format!("provider:{key}"),
        credential,
        crate::database::secrets::provider_secret_env(key, &adapter),
    );
    if secret_ref.as_ref().is_some_and(|reference| {
        crate::database::secrets::SecretRef::parse(reference.clone()).is_err()
    }) {
        return None;
    }
    let config_json = crate::database::provider_config::validate_raw(&adapter, config_json).ok()?;
    Some(std::sync::Arc::new(crate::database::DesiredProvider {
        id,
        key: key.to_owned(),
        kind: kind.to_owned(),
        adapter,
        config_json,
        secret_ref,
        revision,
    }))
}
