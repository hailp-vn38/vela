//! `llm_gateway_models`: the models the gateway serves. Each row is keyed by its model ref
//! without `@account`, so a ref that pins an account uses the same row as the pool ref.

mod validate;
mod view;

pub use view::{GatewayModelRequest, GatewayModelView};

use sqlx::SqlitePool;

use crate::{
    GatewayError, ModelRef, clock::unix_seconds, store::models as sql, store::models::ModelRow,
};

/// What a model row holds, apart from its id and timestamps.
#[derive(Debug, Clone, PartialEq)]
pub struct GatewayModelSettings {
    pub model_ref: ModelRef,
    pub display_name: String,
    pub enabled: bool,
    pub tags: Vec<String>,
    pub context_limit_tokens: Option<u32>,
    pub max_tokens: Option<u32>,
    pub reasoning_effort: Option<String>,
    pub temperature_percent: Option<u16>,
    pub timeout_profile: Option<String>,
    pub first_byte_ms: Option<u32>,
    pub idle_ms: Option<u32>,
    pub max_total_ms: Option<u32>,
    /// Vendor-specific options as a JSON object. See `validate::check_options`.
    pub options_json: Option<String>,
}

impl GatewayModelSettings {
    /// Enabled and tagged `chat`, with no limits or vendor options set.
    pub fn new(model_ref: ModelRef, display_name: String) -> Self {
        Self {
            model_ref,
            display_name,
            enabled: true,
            tags: vec!["chat".to_owned()],
            context_limit_tokens: None,
            max_tokens: None,
            reasoning_effort: None,
            temperature_percent: None,
            timeout_profile: None,
            first_byte_ms: None,
            idle_ms: None,
            max_total_ms: None,
            options_json: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GatewayModel {
    pub id: i64,
    pub settings: GatewayModelSettings,
    pub created_at: i64,
    pub updated_at: i64,
}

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

impl GatewayModel {
    fn try_from_row(row: ModelRow) -> Result<Self, GatewayError> {
        let settings = GatewayModelSettings {
            model_ref: ModelRef::parse(&row.model_ref)
                .map_err(|_| GatewayError::ValidationFailed)?,
            display_name: row.display_name,
            enabled: row.enabled != 0,
            tags: serde_json::from_str(&row.tags_json)
                .map_err(|_| GatewayError::ValidationFailed)?,
            context_limit_tokens: narrow(row.context_limit_tokens)?,
            max_tokens: narrow(row.max_tokens)?,
            reasoning_effort: row.reasoning_effort,
            temperature_percent: narrow(row.temperature_percent)?,
            timeout_profile: row.timeout_profile,
            first_byte_ms: narrow(row.first_byte_ms)?,
            idle_ms: narrow(row.idle_ms)?,
            max_total_ms: narrow(row.max_total_ms)?,
            options_json: row.options_json,
        };
        Ok(Self {
            id: row.id,
            settings,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }
}

fn narrow<T: TryFrom<i64>>(value: Option<i64>) -> Result<Option<T>, GatewayError> {
    value
        .map(|value| T::try_from(value).map_err(|_| GatewayError::ValidationFailed))
        .transpose()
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
