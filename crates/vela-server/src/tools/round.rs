//! Transitional re-exports while tool callers migrate to `outcome` and `limits`.
pub use super::limits::{ToolRoundFailure, ToolRoundLimits};
pub use super::outcome::{ToolOutcome, external_tool_error_class};
