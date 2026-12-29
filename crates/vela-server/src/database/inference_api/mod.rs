//! Inference API Key persistence and atomic audited mutations.

use crate::database::{
    Database,
    audit::{AuditOutcome, audit, audit_conflict_action},
    writes::WriteError,
};
use serde::Serialize;
use sqlx::FromRow;

mod aliases;
pub(crate) mod caches;
pub(crate) mod usage;

#[derive(Clone, Debug, Serialize, FromRow)]
pub(crate) struct KeyRow {
    pub(crate) id: i64,
    pub(crate) name: String,
    pub(crate) key_prefix: String,
    pub(crate) enabled: i64,
    pub(crate) revision: i64,
    pub(crate) created_at: i64,
    pub(crate) updated_at: i64,
    pub(crate) last_used_at: Option<i64>,
    pub(crate) revoked_at: Option<i64>,
}

const KEY_COLUMNS: &str =
    "id, name, key_prefix, enabled, revision, created_at, updated_at, last_used_at, revoked_at";

impl Database {
    pub(crate) async fn list_inference_api_keys(
        &self,
        include_revoked: bool,
    ) -> Result<Vec<KeyRow>, sqlx::Error> {
        let sql = format!(
            "SELECT {KEY_COLUMNS} FROM inference_api_keys WHERE ? = 1 OR revoked_at IS NULL ORDER BY id ASC"
        );
        sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(i64::from(include_revoked))
            .fetch_all(&self.pool)
            .await
    }

    pub(crate) async fn create_inference_api_key(
        &self,
        name: &str,
        key_prefix: &str,
        key_hash: &str,
        request_id: &str,
    ) -> Result<KeyRow, WriteError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|_| WriteError::Unavailable)?;
        let time = crate::database::unix_seconds().unwrap_or_default();
        let id = sqlx::query(
            "INSERT INTO inference_api_keys (name, key_prefix, key_hash, enabled, revision, created_at, updated_at) VALUES (?, ?, ?, 1, 1, ?, ?)",
        )
        .bind(name)
        .bind(key_prefix)
        .bind(key_hash)
        .bind(time)
        .bind(time)
        .execute(&mut *tx)
        .await
        .map_err(WriteError::Mutation)?
        .last_insert_rowid();
        audit(
            &mut *tx,
            request_id,
            "inference_api_key",
            Some(id),
            "create",
            None,
            Some(1),
            AuditOutcome::Success,
            1,
        )
        .await
        .map_err(|_| WriteError::Unavailable)?;
        tx.commit().await.map_err(|_| WriteError::Unavailable)?;
        Ok(KeyRow {
            id,
            name: name.to_owned(),
            key_prefix: key_prefix.to_owned(),
            enabled: 1,
            revision: 1,
            created_at: time,
            updated_at: time,
            last_used_at: None,
            revoked_at: None,
        })
    }

    pub(crate) async fn update_inference_api_key(
        &self,
        key_id: i64,
        expected: i64,
        name: Option<&str>,
        enabled: Option<bool>,
        request_id: &str,
    ) -> Result<KeyRow, WriteError> {
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|_| WriteError::Unavailable)?;
        let sql = format!("SELECT {KEY_COLUMNS} FROM inference_api_keys WHERE id = ?");
        let current: Option<KeyRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(key_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| WriteError::Unavailable)?;
        let Some(mut row) = current else {
            let _ = tx.rollback().await;
            return Err(WriteError::NotFound);
        };
        if row.revoked_at.is_some() {
            let _ = tx.rollback().await;
            return Err(WriteError::Conflict("key_revoked"));
        }
        if row.revision != expected {
            let _ = tx.rollback().await;
            audit_conflict_action(
                &self.pool,
                request_id.to_owned(),
                "inference_api_key",
                key_id,
                expected,
                "update",
            )
            .await;
            return Err(WriteError::Conflict("revision_conflict"));
        }
        let time = crate::database::unix_seconds().unwrap_or_default();
        let new_name = name.map_or_else(|| row.name.clone(), str::to_owned);
        let new_enabled = enabled.map_or(row.enabled, i64::from);
        let result = sqlx::query(
            "UPDATE inference_api_keys SET name = ?, enabled = ?, revision = revision + 1, updated_at = ? WHERE id = ? AND revision = ? AND revoked_at IS NULL",
        )
        .bind(&new_name)
        .bind(new_enabled)
        .bind(time)
        .bind(key_id)
        .bind(expected)
        .execute(&mut *tx)
        .await;
        if !matches!(result, Ok(ref done) if done.rows_affected() == 1) {
            let _ = tx.rollback().await;
            audit_conflict_action(
                &self.pool,
                request_id.to_owned(),
                "inference_api_key",
                key_id,
                expected,
                "update",
            )
            .await;
            return Err(WriteError::Conflict("revision_conflict"));
        }
        audit(
            &mut *tx,
            request_id,
            "inference_api_key",
            Some(key_id),
            "update",
            Some(expected),
            Some(expected + 1),
            AuditOutcome::Success,
            1,
        )
        .await
        .map_err(|_| WriteError::Unavailable)?;
        tx.commit().await.map_err(|_| WriteError::Unavailable)?;
        row.name = new_name;
        row.enabled = new_enabled;
        row.revision = expected + 1;
        row.updated_at = time;
        Ok(row)
    }

    /// Revokes a key. Revoking an already revoked key succeeds without a second audit row.
    pub(crate) async fn revoke_inference_api_key(
        &self,
        key_id: i64,
        request_id: &str,
    ) -> Result<(), WriteError> {
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|_| WriteError::Unavailable)?;
        let current: Option<(i64, Option<i64>)> =
            sqlx::query_as("SELECT revision, revoked_at FROM inference_api_keys WHERE id = ?")
                .bind(key_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|_| WriteError::Unavailable)?;
        let Some((revision, revoked_at)) = current else {
            let _ = tx.rollback().await;
            return Err(WriteError::NotFound);
        };
        if revoked_at.is_some() {
            let _ = tx.rollback().await;
            return Ok(());
        }
        let time = crate::database::unix_seconds().unwrap_or_default();
        sqlx::query(
            "UPDATE inference_api_keys SET enabled = 0, revoked_at = ?, revision = revision + 1, updated_at = ? WHERE id = ? AND revoked_at IS NULL",
        )
        .bind(time)
        .bind(time)
        .bind(key_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| WriteError::Unavailable)?;
        audit(
            &mut *tx,
            request_id,
            "inference_api_key",
            Some(key_id),
            "revoke",
            Some(revision),
            Some(revision + 1),
            AuditOutcome::Success,
            1,
        )
        .await
        .map_err(|_| WriteError::Unavailable)?;
        tx.commit().await.map_err(|_| WriteError::Unavailable)
    }
}
