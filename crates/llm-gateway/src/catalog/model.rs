//! One `llm_gateway_models` row as the catalog hands it out.

use crate::{GatewayError, ModelRef, store::models::ModelRow};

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

impl GatewayModel {
    pub(super) fn try_from_row(row: ModelRow) -> Result<Self, GatewayError> {
        let settings = GatewayModelSettings {
            model_ref: ModelRef::parse(&row.model_ref)
                .map_err(|_| GatewayError::ValidationFailed)?,
            display_name: row.display_name,
            enabled: row.enabled != 0,
            tags: serde_json::from_str(&row.tags_json)
                .map_err(|_| GatewayError::ValidationFailed)?,
            context_limit_tokens: stored_int(row.context_limit_tokens)?,
            max_tokens: stored_int(row.max_tokens)?,
            reasoning_effort: row.reasoning_effort,
            temperature_percent: stored_int(row.temperature_percent)?,
            timeout_profile: row.timeout_profile,
            first_byte_ms: stored_int(row.first_byte_ms)?,
            idle_ms: stored_int(row.idle_ms)?,
            max_total_ms: stored_int(row.max_total_ms)?,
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

/// A stored integer column as the narrower type the settings hold. A value out of range means
/// the row was not written through this catalog, so it fails validation.
fn stored_int<T: TryFrom<i64>>(value: Option<i64>) -> Result<Option<T>, GatewayError> {
    value
        .map(|value| T::try_from(value).map_err(|_| GatewayError::ValidationFailed))
        .transpose()
}
