//! Turning the paths tools receive into vault-relative `wiki/...` or `sources/...`.

use super::ToolError;
use crate::{DocPath, Scope};
use serde_json::Value;

pub(super) fn parse_scope(raw: &str) -> Result<Scope, ToolError> {
    match raw {
        "raw" | "sources" => Ok(Scope::Raw),
        "wiki" => Ok(Scope::Wiki),
        "all" => Ok(Scope::All),
        _ => Err(ToolError::InvalidArguments(format!("invalid scope: {raw}"))),
    }
}

fn with_md(path: &str) -> String {
    if path.ends_with(".md") {
        path.to_owned()
    } else {
        format!("{path}.md")
    }
}

fn validated(vault_path: String) -> Result<String, ToolError> {
    DocPath::parse(&vault_path)?;
    Ok(vault_path)
}

/// A path a caller names to read: `sources/…` and `wiki/…` pick their scope, anything else is a wiki page.
pub(super) fn read_path(file: &str) -> Result<String, ToolError> {
    let clean = file.trim().trim_start_matches('/');
    let vault_path = if clean.starts_with("sources/") || clean.starts_with("wiki/") {
        with_md(clean)
    } else {
        with_md(&format!("wiki/{clean}"))
    };
    validated(vault_path)
}

/// A path inside `scope`; only that scope's own prefix is stripped.
pub(super) fn scoped_path(scope: Scope, file: &str) -> Result<String, ToolError> {
    let dir = match scope {
        Scope::Raw => "sources",
        _ => "wiki",
    };
    let clean = file.trim().trim_start_matches('/');
    let relative = clean.strip_prefix(&format!("{dir}/")).unwrap_or(clean);
    validated(format!("{dir}/{}", with_md(relative)))
}

/// `scope` argument of a write tool: `wiki` or `sources`.
pub(super) fn write_scope(args: &Value) -> Result<Scope, ToolError> {
    match parse_scope(args.get("scope").and_then(Value::as_str).unwrap_or("wiki"))? {
        Scope::All => Err(ToolError::InvalidArguments("invalid scope: all".into())),
        scope => Ok(scope),
    }
}

pub(super) fn str_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, ToolError> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| ToolError::InvalidArguments(format!("missing {key}")))
}

pub(super) fn usize_arg(args: &Value, key: &str) -> Option<usize> {
    args.get(key).and_then(Value::as_u64).map(|n| n as usize)
}
