//! The single stored row of System settings (ADR 0173).

use super::{
    Database, DatabaseError,
    audit::{AuditOutcome, audit, audit_conflict},
    map_sqlx_error,
    writes::WriteError,
};

#[derive(Clone, sqlx::FromRow)]
pub(crate) struct StoredSystemSettings {
    /// One object per saved section.
    pub settings_json: String,
    pub broker_credential: Option<String>,
    pub client_credential: Option<String>,
    pub revision: i64,
}

impl Database {
    pub(crate) async fn system_settings(&self) -> Result<StoredSystemSettings, DatabaseError> {
        sqlx::query_as(
            "SELECT settings_json,broker_credential,client_credential,revision \
             FROM system_settings WHERE id=1",
        )
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx_error)
    }

    /// Writes `next` over the row at `next.revision` and returns the new revision.
    pub(crate) async fn save_system_settings(
        &self,
        next: &StoredSystemSettings,
        request: &str,
    ) -> Result<i64, WriteError> {
        let expected = next.revision;
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(WriteError::Sql)?;
        let updated = sqlx::query(
            "UPDATE system_settings SET settings_json=?,broker_credential=?,client_credential=?,\
             revision=revision+1,updated_at=? WHERE id=1 AND revision=?",
        )
        .bind(&next.settings_json)
        .bind(&next.broker_credential)
        .bind(&next.client_credential)
        .bind(super::unix_seconds().unwrap_or_default())
        .bind(expected)
        .execute(&mut *tx)
        .await
        .map_err(WriteError::Sql)?;
        if updated.rows_affected() != 1 {
            let _ = tx.rollback().await;
            audit_conflict(&self.pool, request.into(), "system_settings", 1, expected).await;
            return Err(WriteError::Conflict("revision_conflict"));
        }
        audit(
            &mut *tx,
            request,
            "system_settings",
            Some(1),
            "update",
            Some(expected),
            Some(expected + 1),
            AuditOutcome::Success,
            1,
        )
        .await
        .map_err(WriteError::Sql)?;
        tx.commit().await.map_err(WriteError::Sql)?;
        Ok(expected + 1)
    }
}
