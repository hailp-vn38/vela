//! Host tool definitions and input validation before dispatch.
use super::{permissions::Effective, validate_args};
use crate::{HostTool, ModelTool};
use std::{collections::BTreeMap, sync::Arc};

pub(crate) fn definitions(
    tools: &BTreeMap<String, Arc<dyn HostTool>>,
    effective: &Effective,
) -> Vec<ModelTool> {
    tools
        .values()
        .map(|tool| tool.descriptor())
        .filter(|descriptor| effective.tools.contains(&descriptor.name))
        .map(|descriptor| ModelTool {
            name: descriptor.name,
            description: descriptor.description,
            input_schema: descriptor.input_schema,
        })
        .collect()
}

pub(crate) fn validate_host_call(
    tools: &BTreeMap<String, Arc<dyn HostTool>>,
    effective: &Effective,
    name: &str,
    arguments: &serde_json::Value,
) -> Result<Arc<dyn HostTool>, &'static str> {
    if !effective.tools.contains(name) {
        return Err("TOOL_NOT_ALLOWED");
    }
    let tool = tools.get(name).ok_or("TOOL_UNAVAILABLE")?;
    validate_args(&tool.descriptor().input_schema, arguments).map_err(|_| "INVALID_ARGUMENTS")?;
    Ok(tool.clone())
}

pub(crate) fn skill_definition() -> ModelTool {
    ModelTool { name: "skill".into(), description: "Load the full instructions of a specialist skill by id. Only skills listed in <available_skills> can be loaded.".into(), input_schema: serde_json::json!({"type":"object", "properties":{"id":{"type":"string"}}, "required":["id"], "additionalProperties":false}) }
}

pub(crate) fn artifact_read_definition() -> ModelTool {
    ModelTool { name: "artifact_read".into(), description: "Read a bounded UTF-8 text excerpt from a committed artifact in the current session family by artifact_id.".into(), input_schema: serde_json::json!({"type":"object", "properties":{"artifact_id":{"type":"string"},"offset_bytes":{"type":"integer"},"max_bytes":{"type":"integer"}}, "required":["artifact_id"], "additionalProperties":false}) }
}
