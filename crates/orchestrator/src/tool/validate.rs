use super::*;
pub(crate) fn validate_descriptor(d: &ToolDescriptor) -> Result<(), OrchestratorError> {
    if !valid_tool_name(&d.name) {
        return Err(OrchestratorError::config(
            ConfigReason::InvalidToolName,
            "tool name must match [a-z][a-z0-9_]{0,63}",
        ));
    }
    if RESERVED_TOOL_NAMES.contains(&d.name.as_str()) {
        return Err(OrchestratorError::config(
            ConfigReason::ReservedToolName,
            format!("tool name '{}' is reserved for a built-in tool", d.name),
        ));
    }
    if d.description.trim().is_empty() {
        return Err(OrchestratorError::config(
            ConfigReason::InvalidToolDescriptor,
            format!("tool '{}': description must not be empty", d.name),
        ));
    }
    validate_schema(&d.name, &d.input_schema)
}

/// Kiểm tra cấu trúc tối thiểu: object schema, `properties` là object,
/// `required` là danh sách tên nằm trong `properties`.
fn validate_schema(tool: &str, schema: &serde_json::Value) -> Result<(), OrchestratorError> {
    let bad = |msg: &str| {
        Err(OrchestratorError::config(
            ConfigReason::InvalidToolSchema,
            format!("tool '{tool}': {msg}"),
        ))
    };
    let Some(obj) = schema.as_object() else {
        return bad("input_schema must be a JSON object");
    };
    if obj.get("type").and_then(|t| t.as_str()) != Some("object") {
        return bad("input_schema.type must be \"object\"");
    }
    let props = match obj.get("properties") {
        None => None,
        Some(p) => match p.as_object() {
            Some(m) => Some(m),
            None => return bad("input_schema.properties must be an object"),
        },
    };
    if let Some(req) = obj.get("required") {
        let Some(list) = req.as_array() else {
            return bad("input_schema.required must be an array");
        };
        for r in list {
            let Some(name) = r.as_str() else {
                return bad("input_schema.required entries must be strings");
            };
            if !props.is_some_and(|p| p.contains_key(name)) {
                return bad("input_schema.required references an undeclared property");
            }
        }
    }
    Ok(())
}
