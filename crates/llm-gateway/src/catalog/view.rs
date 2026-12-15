//! The admin shape of a model row: what the API returns and what it accepts.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{GatewayError, GatewayVendor, ModelRef};

use super::{GatewayModel, GatewayModelSettings};

/// One `llm_gateway_models` row as the admin API returns it. `id` names the row in URLs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GatewayModelView {
    pub id: i64,
    pub model_ref: String,
    pub vendor: GatewayVendor,
    pub model: String,
    pub display_name: String,
    pub enabled: bool,
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_limit_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature_percent: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_profile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_byte_ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub idle_ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_total_ms: Option<u32>,
    /// Vendor options as a JSON object. No vendor reads an option, so it is empty.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Value>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<&GatewayModel> for GatewayModelView {
    fn from(model: &GatewayModel) -> Self {
        let settings = &model.settings;
        Self {
            id: model.id,
            model_ref: settings.model_ref.to_string(),
            vendor: settings.model_ref.vendor(),
            model: settings.model_ref.model().to_owned(),
            display_name: settings.display_name.clone(),
            enabled: settings.enabled,
            tags: settings.tags.clone(),
            context_limit_tokens: settings.context_limit_tokens,
            max_tokens: settings.max_tokens,
            reasoning_effort: settings.reasoning_effort.clone(),
            temperature_percent: settings.temperature_percent,
            timeout_profile: settings.timeout_profile.clone(),
            first_byte_ms: settings.first_byte_ms,
            idle_ms: settings.idle_ms,
            max_total_ms: settings.max_total_ms,
            options: settings
                .options_json
                .as_deref()
                .and_then(|raw| serde_json::from_str(raw).ok()),
            created_at: model.created_at,
            updated_at: model.updated_at,
        }
    }
}

/// The body of a create or replace. `model_ref` is the canonical ref without `@account`.
#[derive(Debug, Clone, Deserialize)]
pub struct GatewayModelRequest {
    pub model_ref: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    #[serde(default = "chat_by_default")]
    pub tags: Vec<String>,
    #[serde(default)]
    pub context_limit_tokens: Option<u32>,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub temperature_percent: Option<u16>,
    #[serde(default)]
    pub timeout_profile: Option<String>,
    #[serde(default)]
    pub first_byte_ms: Option<u32>,
    #[serde(default)]
    pub idle_ms: Option<u32>,
    #[serde(default)]
    pub max_total_ms: Option<u32>,
    #[serde(default)]
    pub options: Option<Value>,
}

fn enabled_by_default() -> bool {
    true
}

fn chat_by_default() -> Vec<String> {
    vec!["chat".to_owned()]
}

impl GatewayModelRequest {
    /// Checks the ref and builds the row settings. A ref with `@account` is refused: the catalog
    /// holds models, and accounts are chosen per call by their pool.
    pub fn into_settings(self) -> Result<GatewayModelSettings, GatewayError> {
        let model_ref =
            ModelRef::parse(&self.model_ref).map_err(|_| GatewayError::ValidationFailed)?;
        if model_ref.account().is_some() {
            return Err(GatewayError::ValidationFailed);
        }
        let display_name = match self.display_name.trim() {
            "" => model_ref.to_string(),
            name => name.to_owned(),
        };
        Ok(GatewayModelSettings {
            model_ref,
            display_name,
            enabled: self.enabled,
            tags: self.tags,
            context_limit_tokens: self.context_limit_tokens,
            max_tokens: self.max_tokens,
            reasoning_effort: self.reasoning_effort,
            temperature_percent: self.temperature_percent,
            timeout_profile: self.timeout_profile,
            first_byte_ms: self.first_byte_ms,
            idle_ms: self.idle_ms,
            max_total_ms: self.max_total_ms,
            options_json: self.options.map(|options| options.to_string()),
        })
    }
}
