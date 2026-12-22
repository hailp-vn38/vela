//! API Model Alias writes. Each write commits with its audit row in one transaction.

use crate::database::{
    Database,
    audit::{AuditOutcome, audit},
    writes::WriteError,
};

impl Database {
    /// Sets the alias of a gateway model by its model ref, replacing its previous one. An alias
    /// held by another model is a conflict. `model_id` is the `llm_gateway_models` row, for audit.
    pub(crate) async fn set_inference_api_alias(
        &self,
        model_ref: &str,
        model_id: i64,
        alias: &str,
        request_id: &str,
    ) -> Result<(), WriteError> {
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|_| WriteError::Unavailable)?;
        let holder: Option<String> =
            sqlx::query_scalar("SELECT model_ref FROM inference_api_aliases WHERE alias = ?")
                .bind(alias)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|_| WriteError::Unavailable)?;
        if holder.is_some_and(|owner| owner != model_ref) {
            let _ = tx.rollback().await;
            return Err(WriteError::Conflict("alias_conflict"));
        }
        let time = crate::database::unix_seconds().unwrap_or_default();
        sqlx::query(
            "INSERT INTO inference_api_aliases (alias, model_ref, created_at) \
             VALUES (?, ?, ?) \
             ON CONFLICT(model_ref) DO UPDATE SET alias = excluded.alias, created_at = excluded.created_at",
        )
        .bind(alias)
        .bind(model_ref)
        .bind(time)
        .execute(&mut *tx)
        .await
        .map_err(WriteError::Mutation)?;
        audit(
            &mut *tx,
            request_id,
            "inference_api_alias",
            Some(model_id),
            "set",
            None,
            None,
            AuditOutcome::Success,
            1,
        )
        .await
        .map_err(|_| WriteError::Unavailable)?;
        tx.commit().await.map_err(|_| WriteError::Unavailable)
    }

    /// Removes the alias of a gateway model. Removing when none is set succeeds without an audit row.
    pub(crate) async fn delete_inference_api_alias(
        &self,
        model_ref: &str,
        model_id: i64,
        request_id: &str,
    ) -> Result<(), WriteError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|_| WriteError::Unavailable)?;
        let removed = sqlx::query("DELETE FROM inference_api_aliases WHERE model_ref = ?")
            .bind(model_ref)
            .execute(&mut *tx)
            .await
            .map_err(|_| WriteError::Unavailable)?
            .rows_affected();
        if removed == 0 {
            let _ = tx.rollback().await;
            return Ok(());
        }
        audit(
            &mut *tx,
            request_id,
            "inference_api_alias",
            Some(model_id),
            "delete",
            None,
            None,
            AuditOutcome::Success,
            removed,
        )
        .await
        .map_err(|_| WriteError::Unavailable)?;
        tx.commit().await.map_err(|_| WriteError::Unavailable)
    }
}
