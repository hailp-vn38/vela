//! The small JSON Schema subset recipes use for their parameters.
use super::{RecipeValidationError, validation};
use serde_json::Value;

/// Validate the deliberately small JSON Schema subset supported by task recipes.
pub fn validate_recipe_params(
    schema: &Value,
    params: &Value,
) -> Result<Value, RecipeValidationError> {
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
        return Err(validation(
            "params_schema",
            "recipe params_schema must define properties",
        ));
    };
    let object = params
        .as_object()
        .ok_or_else(|| validation("params", "parameters must be an object"))?;
    if let Some((key, _)) = object
        .iter()
        .find(|(key, _)| !properties.contains_key(*key))
    {
        return Err(validation(&format!("params.{key}"), "unknown parameter"));
    }
    if let Some(required) = schema.get("required").and_then(Value::as_array) {
        for key in required.iter().filter_map(Value::as_str) {
            if !object.contains_key(key) {
                if let Some(default) = properties.get(key).and_then(|p| p.get("default")) {
                    let _ = default;
                } else {
                    return Err(validation(
                        &format!("params.{key}"),
                        "required parameter is missing",
                    ));
                }
            }
        }
    }
    let mut normalized = object.clone();
    for (key, property) in properties {
        if !normalized.contains_key(key) {
            if let Some(default) = property.get("default") {
                normalized.insert(key.clone(), default.clone());
            }
            continue;
        }
        let value = &normalized[key];
        let kind = property
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let valid = match kind {
            "string" => value.is_string(),
            "integer" => value.as_i64().is_some_and(|n| {
                property
                    .get("minimum")
                    .and_then(Value::as_i64)
                    .is_none_or(|min| n >= min)
                    && property
                        .get("maximum")
                        .and_then(Value::as_i64)
                        .is_none_or(|max| n <= max)
            }),
            "boolean" => value.is_boolean(),
            "array" => {
                property
                    .get("items")
                    .and_then(|i| i.get("type"))
                    .and_then(Value::as_str)
                    == Some("string")
                    && value
                        .as_array()
                        .is_some_and(|items| items.iter().all(Value::is_string))
            }
            _ => false,
        };
        if !valid {
            return Err(validation(
                &format!("params.{key}"),
                "value does not match the recipe parameter schema",
            ));
        }
        if let Some(options) = property.get("enum").and_then(Value::as_array) {
            if !options.contains(value) {
                return Err(validation(
                    &format!("params.{key}"),
                    "value is not an allowed option",
                ));
            }
        }
        if property.get("format").and_then(Value::as_str) == Some("uri") {
            let text = value.as_str().unwrap_or_default();
            if !(text.starts_with("http://") || text.starts_with("https://")) {
                return Err(validation(
                    &format!("params.{key}"),
                    "value must be an http(s) URI",
                ));
            }
        }
    }
    Ok(Value::Object(normalized))
}

/// Validate the supported JSON Schema subset at registration time, before any Task can be made.
pub fn validate_recipe_schema(schema: &Value) -> Result<(), RecipeValidationError> {
    if schema.get("type").and_then(Value::as_str) != Some("object") {
        return Err(validation(
            "params_schema.type",
            "recipe params schema must be an object",
        ));
    }
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
        return Err(validation(
            "params_schema.properties",
            "recipe params schema must define properties",
        ));
    };
    if schema.get("additionalProperties").and_then(Value::as_bool) == Some(true) {
        return Err(validation(
            "params_schema.additionalProperties",
            "additional properties must be disabled",
        ));
    }
    if let Some(required) = schema.get("required") {
        let Some(required) = required.as_array() else {
            return Err(validation(
                "params_schema.required",
                "required must be an array of parameter names",
            ));
        };
        for name in required.iter().filter_map(Value::as_str) {
            if !properties.contains_key(name) {
                return Err(validation(
                    "params_schema.required",
                    "required names must reference declared parameters",
                ));
            }
        }
    }
    for (name, property) in properties {
        let path = format!("params_schema.properties.{name}");
        let kind = property
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        match kind {
            "string" => {
                if property
                    .get("format")
                    .is_some_and(|format| format.as_str() != Some("uri"))
                {
                    return Err(validation(
                        &format!("{path}.format"),
                        "only string format 'uri' is supported",
                    ));
                }
                if property
                    .get("x-options-source")
                    .is_some_and(|source| !source.is_string())
                {
                    return Err(validation(
                        &format!("{path}.x-options-source"),
                        "x-options-source must be a string",
                    ));
                }
            }
            "integer" => {
                let min = property.get("minimum").and_then(Value::as_i64);
                let max = property.get("maximum").and_then(Value::as_i64);
                if property.get("minimum").is_some_and(|_| min.is_none())
                    || property.get("maximum").is_some_and(|_| max.is_none())
                {
                    return Err(validation(
                        &path,
                        "integer minimum and maximum must be integers",
                    ));
                }
                if min
                    .zip(max)
                    .is_some_and(|(minimum, maximum)| minimum > maximum)
                {
                    return Err(validation(&path, "integer minimum must not exceed maximum"));
                }
            }
            "boolean" => {}
            "array"
                if property
                    .get("items")
                    .and_then(|items| items.get("type"))
                    .and_then(Value::as_str)
                    == Some("string") => {}
            _ => {
                return Err(validation(
                    &format!("{path}.type"),
                    "unsupported recipe parameter type",
                ))
            }
        }
        if let Some(options) = property.get("enum") {
            if !options.as_array().is_some_and(|values| !values.is_empty()) {
                return Err(validation(
                    &format!("{path}.enum"),
                    "enum must be a non-empty array",
                ));
            }
        }
    }
    Ok(())
}

