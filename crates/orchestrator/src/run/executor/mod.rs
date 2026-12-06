//! Tool input validation and bounded outcome normalization.
use std::time::Duration;
mod outcome;
pub(super) mod permissions;
mod schema;
pub(crate) use outcome::{safe_name, truncate_utf8};
pub(crate) use schema::validate_args;
const SKILL_TOOL: &str = "skill";
const ARTIFACT_READ_TOOL: &str = "artifact_read";
const CODE_TOO_LARGE: &str = "TOOL_OUTPUT_TOO_LARGE";
#[derive(Debug, Clone, Copy)]
pub(crate) struct ToolLimits {
    pub timeout: Duration,
    pub model_cap_bytes: usize,
    pub hard_cap_bytes: usize,
    pub progress_interval: Duration,
    pub shutdown_grace: Duration,
}
impl ToolLimits {
    pub(crate) fn from_runtime(runtime: &crate::RuntimeConfig) -> Self {
        Self {
            timeout: runtime.tool_timeout,
            model_cap_bytes: runtime.tool_output_cap_bytes,
            hard_cap_bytes: runtime.tool_result_hard_cap_bytes,
            progress_interval: runtime.progress_min_interval,
            shutdown_grace: runtime.shutdown_grace,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Settled {
    pub failed: bool,
    pub model_text: String,
    pub result_json: String,
    pub error_code: Option<String>,
}
pub(super) mod catalog;

pub(super) mod dispatch;
