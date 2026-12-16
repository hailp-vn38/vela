//! Reads and writes `llm_gateway_models`, and refuses a model the catalog does not serve.

use sqlx::SqlitePool;

use super::{GatewayModel, GatewayModelSettings, validate};
use crate::{GatewayError, ModelRef, clock::unix_seconds, store::models as sql};

/// Reads and writes `llm_gateway_models`. Without a pool every call fails with
/// `DatabaseUnavailable`.
#[derive(Debug, Clone)]
pub struct GatewayModels {
    pool: Option<SqlitePool>,
}

impl GatewayModels {
    pub fn new(pool: Option<SqlitePool>) -> Self {
        Self { pool }
    }

    pub async fn list(&self) -> Result<Vec<GatewayModel>, GatewayError> {
        sql::list(self.pool()?)
            .await
            .map_err(database_error)?
            .into_iter()
            .map(GatewayModel::try_from_row)
            .collect()
    }

    /// The row for `model`. An `@account` in the ref is ignored.
    pub async fn get(&self, model: &ModelRef) -> Result<Option<GatewayModel>, GatewayError> {
        sql::get_by_key(self.pool()?, &model.model_key())
            .await
            .map_err(database_error)?
            .map(GatewayModel::try_from_row)
            .transpose()
    }

    /// The row for `model` when the catalog serves it: present, enabled and readable. Any other
    /// case logs a warning that names the ref and returns `None`, so the caller refuses the call
    /// before any account is leased (G5).
    pub async fn served(&self, model: &ModelRef) -> Option<GatewayModel> {
        match self.get(model).await {
            Ok(Some(row)) if row.settings.enabled => Some(row),
            Ok(Some(_)) => {
                refuse_model(model, "disabled");
                None
            }
            Ok(None) => {
                refuse_model(model, "unknown");
                None
            }
            Err(_) => {
                refuse_model(model, "catalog_unavailable");
                None
            }
        }
    }

    pub async fn create(
        &self,
        mut settings: GatewayModelSettings,
    ) -> Result<GatewayModel, GatewayError> {
        let pool = self.pool()?;
        let tags_json = validate::prepare(&mut settings)?;
        let id = sql::insert(pool, &settings, &tags_json, now_seconds())
            .await
            .map_err(database_error)?;
        self.load(id).await
    }

    pub async fn update(
        &self,
        id: i64,
        mut settings: GatewayModelSettings,
    ) -> Result<GatewayModel, GatewayError> {
        let pool = self.pool()?;
        let tags_json = validate::prepare(&mut settings)?;
        let found = sql::update(pool, id, &settings, &tags_json, now_seconds())
            .await
            .map_err(database_error)?;
        if !found {
            return Err(GatewayError::PoolModelNotFound);
        }
        self.load(id).await
    }

    pub async fn delete(&self, id: i64) -> Result<(), GatewayError> {
        let found = sql::delete(self.pool()?, id)
            .await
            .map_err(database_error)?;
        if found {
            Ok(())
        } else {
            Err(GatewayError::PoolModelNotFound)
        }
    }

    fn pool(&self) -> Result<&SqlitePool, GatewayError> {
        self.pool.as_ref().ok_or(GatewayError::DatabaseUnavailable)
    }

    async fn load(&self, id: i64) -> Result<GatewayModel, GatewayError> {
        sql::get_by_id(self.pool()?, id)
            .await
            .map_err(database_error)?
            .ok_or(GatewayError::PoolModelNotFound)
            .and_then(GatewayModel::try_from_row)
    }
}

/// A CHECK or UNIQUE violation means the input is wrong; anything else is the database.
fn database_error(error: sqlx::Error) -> GatewayError {
    match &error {
        sqlx::Error::Database(db) if db.is_unique_violation() || db.is_check_violation() => {
            GatewayError::ValidationFailed
        }
        _ => GatewayError::DatabaseUnavailable,
    }
}

fn now_seconds() -> i64 {
    unix_seconds().unwrap_or(0)
}

/// Logs why the catalog refused `model`. The warning names the ref, so an operator can find it.
fn refuse_model(model: &ModelRef, reason: &'static str) {
    tracing::warn!(
        event = "llm_gateway_model_refused",
        model_ref = %model,
        reason,
        "LLM Gateway refused a model ref that the catalog does not serve"
    );
}
