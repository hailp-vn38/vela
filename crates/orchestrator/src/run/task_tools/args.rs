//! Reading the arguments of a tool call.
use crate::{ErrorCode, OrchestratorError};
use serde_json::Value;

pub(super) fn invalid(message: impl Into<String>) -> OrchestratorError {
    OrchestratorError::new(ErrorCode::InvalidInput, message)
}

pub(super) fn req_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, OrchestratorError> {
    opt_str(args, key).ok_or_else(|| invalid(format!("missing or empty required field '{key}'")))
}

pub(super) fn opt_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub(super) fn string_vec(args: &Value, key: &str) -> Vec<String> {
    args.get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn opt_u32(args: &Value, key: &str) -> Option<u32> {
    args.get(key)
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
}
