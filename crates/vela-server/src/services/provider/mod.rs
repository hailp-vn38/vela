pub mod diagnostic;
pub mod health;
pub mod prewarm;
pub mod runtime;
pub mod test;
pub(crate) mod test_credentials;

use crate::database::{Database, DesiredProvider};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SnapshotError {
    NotFound,
    Disabled,
    WrongKind,
    Configuration,
    Database,
}

/// Builds the desired snapshot of one database provider key. Shared by diagnostics and the
/// Inference API so both read the same row, enabled check, kind check and secret reference.
pub(crate) async fn desired_provider_by_key(
    db: &Database,
    key: &str,
    expected_kind: Option<&str>,
) -> Result<DesiredProvider, SnapshotError> {
    let (id, provider_key, provider_type, adapter, config, revision, enabled, credential) = db
        .provider_row_by_key(key)
        .await
        .map_err(|error| match error {
            sqlx::Error::RowNotFound => SnapshotError::NotFound,
            _ => SnapshotError::Database,
        })?;
    if enabled == 0 {
        return Err(SnapshotError::Disabled);
    }
    if expected_kind.is_some_and(|kind| provider_type != kind) {
        return Err(SnapshotError::WrongKind);
    }
    let config_json = config.ok_or(SnapshotError::Configuration)?;
    let secret_ref = crate::database::credentials::reference(
        &format!("provider:{provider_key}"),
        credential.as_deref(),
        crate::database::secrets::provider_secret_env_for_config(
            &provider_key,
            &adapter,
            &config_json,
        ),
    );
    Ok(DesiredProvider {
        id,
        key: provider_key,
        kind: provider_type,
        adapter,
        config_json,
        secret_ref,
        revision,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::DatabaseConfig, database::credentials};

    async fn database() -> Database {
        Database::connect(&DatabaseConfig {
            url: "sqlite::memory:".into(),
            max_connections: 1,
            ..Default::default()
        })
        .await
        .unwrap()
    }

    async fn insert(db: &Database, key: &str, kind: &str, enabled: i64, credential: Option<&str>) {
        sqlx::query(
            "INSERT INTO providers (key,name,type,adapter,config_json,credential_json,enabled,created_at,updated_at) VALUES (?,?,?,'openai','{}',?,?,1,1)",
        )
        .bind(key)
        .bind(key)
        .bind(kind)
        .bind(credential)
        .bind(enabled)
        .execute(db.pool())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn missing_key_is_not_found() {
        let db = database().await;
        assert_eq!(
            desired_provider_by_key(&db, "absent", None).await,
            Err(SnapshotError::NotFound)
        );
    }

    #[tokio::test]
    async fn disabled_provider_is_rejected() {
        let db = database().await;
        insert(&db, "off", "llm", 0, None).await;
        assert_eq!(
            desired_provider_by_key(&db, "off", None).await,
            Err(SnapshotError::Disabled)
        );
    }

    #[tokio::test]
    async fn expected_kind_mismatch_is_rejected() {
        let db = database().await;
        insert(&db, "chat", "llm", 1, None).await;
        assert_eq!(
            desired_provider_by_key(&db, "chat", Some("tts")).await,
            Err(SnapshotError::WrongKind)
        );
    }

    #[tokio::test]
    async fn snapshot_carries_secret_reference_for_stored_credential() {
        let db = database().await;
        insert(&db, "chat", "llm", 1, Some("{}")).await;
        let provider = desired_provider_by_key(&db, "chat", Some("llm"))
            .await
            .unwrap();
        assert_eq!(provider.key, "chat");
        assert_eq!(provider.kind, "llm");
        assert_eq!(
            provider.secret_ref,
            credentials::reference("provider:chat", Some("{}"), None)
        );
        assert!(provider.secret_ref.is_some());
    }
}
