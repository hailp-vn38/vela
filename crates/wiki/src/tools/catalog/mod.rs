//! Tool definitions: one name, one description, one JSON Schema each.

mod read;
mod write;

use super::{Policy, ToolSpec, is_read_only};
use serde_json::Value;

fn spec(name: &str, description: &str, parameters: Value) -> ToolSpec {
    ToolSpec {
        name: name.to_owned(),
        description: description.to_owned(),
        parameters,
    }
}

/// The tools `policy` lets a caller see.
pub(super) fn definitions(policy: &Policy) -> Vec<ToolSpec> {
    read::specs()
        .into_iter()
        .chain(write::specs())
        .filter(|tool| {
            !policy.hidden.contains(tool.name.as_str())
                && (policy.allow_write || is_read_only(&tool.name))
        })
        .collect()
}

/// Whether `name` is a catalog tool that `policy` has not withheld.
pub(super) fn is_listed(policy: &Policy, name: &str) -> bool {
    definitions(policy).iter().any(|tool| tool.name == name)
}
