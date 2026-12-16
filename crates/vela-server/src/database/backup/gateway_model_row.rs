//! The `llm_gateway_models` rows a backup carries.

use serde::{Deserialize, Serialize};

/// One `llm_gateway_models` row. A backup from before that table has none, so the field defaults.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct BackupLlmGatewayModelRow {
    pub model_ref: String,
    pub vendor: String,
    pub model: String,
    pub display_name: String,
    pub enabled: i64,
    pub tags_json: String,
    pub context_limit_tokens: Option<i64>,
    pub max_tokens: Option<i64>,
    pub reasoning_effort: Option<String>,
    pub temperature_percent: Option<i64>,
    pub timeout_profile: Option<String>,
    pub first_byte_ms: Option<i64>,
    pub idle_ms: Option<i64>,
    pub max_total_ms: Option<i64>,
    pub options_json: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}
