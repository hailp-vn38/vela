use crate::tools::{
    outcome::ToolOutcome,
    outcome::{FailureClass, ToolFailure, ToolSource},
};

fn normalized_device_outcome(result: serde_json::Value, max_chars: usize) -> ToolOutcome {
    let is_error = result
        .get("isError")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    use unicode_normalization::UnicodeNormalization;
    let content = result
        .get("content")
        .and_then(serde_json::Value::as_array)
        .map(|content| {
            content
                .iter()
                .filter_map(|item| item.get("text").and_then(serde_json::Value::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    let sanitized: String = content
        .nfc()
        .filter(|character| {
            matches!(character, '\n' | '\t')
                || (!character.is_control()
                    && !matches!(*character, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'))
        })
        .collect();
    let mut chars = sanitized.chars();
    let content: String = chars.by_ref().take(max_chars).collect();
    let truncated = chars.next().is_some();
    ToolOutcome {
        ok: !is_error,
        code: is_error.then(|| {
            ToolFailure::source(ToolSource::Device, FailureClass::Error)
                .code()
                .into()
        }),
        content,
        truncated,
        speak: None,
    }
}

fn parse_json_value(raw: &str) -> Option<serde_json::Value> {
    let raw = raw.trim_start_matches('\u{feff}').trim();
    let value = serde_json::from_str(raw).ok()?;
    match value {
        serde_json::Value::String(inner) => {
            serde_json::from_str(inner.trim_start_matches('\u{feff}').trim()).ok()
        }
        value => Some(value),
    }
}

fn action_response_from_object(value: &serde_json::Value) -> Option<String> {
    let object = value.as_object()?;
    if object.get("success").and_then(serde_json::Value::as_bool) == Some(false) {
        return None;
    }
    if object.get("action").and_then(serde_json::Value::as_str) != Some("RESPONSE") {
        return None;
    }
    object
        .get("response")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|response| !response.is_empty())
        .map(str::to_owned)
}

fn extract_device_action_response(value: &serde_json::Value) -> Option<String> {
    if value.get("success").and_then(serde_json::Value::as_bool) == Some(false) {
        return None;
    }
    action_response_from_object(value).or_else(|| {
        value
            .get("vision_analysis")
            .and_then(action_response_from_object)
    })
}

fn parse_device_direct_response(result: &serde_json::Value) -> Option<String> {
    if result.get("isError").and_then(serde_json::Value::as_bool) == Some(true) {
        return None;
    }
    result.get("content")?.as_array()?.iter().find_map(|item| {
        if item.get("type").and_then(serde_json::Value::as_str) != Some("text") {
            return None;
        }
        let value = parse_json_value(item.get("text")?.as_str()?)?;
        extract_device_action_response(&value)
    })
}

/// Removes the known camera image field from JSON tool text before it can enter LLM history.
///
/// This deliberately follows only the explicit top-level wrapper contract rather than scanning
/// arbitrary client-provided JSON recursively.
fn redact_photo_data_from_tool_result(mut result: serde_json::Value) -> serde_json::Value {
    let Some(content) = result
        .get_mut("content")
        .and_then(serde_json::Value::as_array_mut)
    else {
        return result;
    };
    for item in content {
        let Some(raw) = item
            .get("text")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
        else {
            continue;
        };
        let Some(serde_json::Value::Object(mut object)) = parse_json_value(&raw) else {
            continue;
        };
        if object.remove("photo_data").is_some() {
            item["text"] = serde_json::Value::Object(object).to_string().into();
        }
    }
    result
}

/// Converts one Device MCP response into the shared outcome while keeping Device-specific
/// response classification, image redaction and text normalization inside the Device adapter.
pub(crate) fn device_outcome(result: serde_json::Value, max_chars: usize) -> ToolOutcome {
    if let Some(response) = parse_device_direct_response(&result) {
        let mut outcome = normalized_device_outcome(
            serde_json::json!({"content":[{"text":response}]}),
            max_chars,
        );
        outcome.speak = (!outcome.content.trim().is_empty()).then(|| outcome.content.clone());
        outcome
    } else {
        normalized_device_outcome(redact_photo_data_from_tool_result(result), max_chars)
    }
}

pub(crate) fn log_action_envelope_shape(result: &serde_json::Value, tool: &str) {
    const MAX_LOGGED_TEXT_ENVELOPES: usize = 8;
    let is_error = result
        .get("isError")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let content = result.get("content").and_then(serde_json::Value::as_array);
    let content_count = content.map_or(0, Vec::len);
    let text_item_count = content
        .map(|items| {
            items
                .iter()
                .filter(|item| item.get("type").and_then(serde_json::Value::as_str) == Some("text"))
                .count()
        })
        .unwrap_or_default();
    let text_envelopes = content
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    (item.get("type").and_then(serde_json::Value::as_str) == Some("text"))
                        .then(|| {
                            item.get("text")
                                .and_then(serde_json::Value::as_str)
                                .map(|raw| match parse_json_value(raw) {
                                    Some(serde_json::Value::Object(object)) => {
                                        let vision = object.get("vision_analysis");
                                        serde_json::json!({
                                            "bytes": raw.len(),
                                            "json_valid": true,
                                            "root_type": "object",
                                            "root_keys": object.keys().filter(|key| matches!(key.as_str(), "success" | "action" | "response" | "vision_analysis" | "photo_data" | "photo_width" | "photo_height")).collect::<Vec<_>>(),
                                            "has_action": object.contains_key("action"),
                                            "has_response": object.contains_key("response"),
                                            "has_vision_analysis": vision.is_some(),
                                            "has_photo_data": object.contains_key("photo_data"),
                                            "nested_action": vision.and_then(|value| value.get("action")).and_then(serde_json::Value::as_str),
                                            "nested_response_present": vision.and_then(|value| value.get("response")).and_then(serde_json::Value::as_str).is_some_and(|text| !text.trim().is_empty()),
                                        })
                                    }
                                    Some(serde_json::Value::String(_)) => serde_json::json!({"bytes": raw.len(), "json_valid": true, "root_type": "string"}),
                                    Some(serde_json::Value::Array(_)) => serde_json::json!({"bytes": raw.len(), "json_valid": true, "root_type": "array"}),
                                    Some(_) => serde_json::json!({"bytes": raw.len(), "json_valid": true, "root_type": "other"}),
                                    None => serde_json::json!({"bytes": raw.len(), "json_valid": false}),
                                })
                        })
                        .flatten()
                })
                .take(MAX_LOGGED_TEXT_ENVELOPES)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    tracing::info!(
        event = "mcp_tool_result_shape",
        tool,
        is_error,
        content_count,
        text_item_count,
        text_items_truncated = text_item_count > text_envelopes.len(),
        text_envelopes = ?text_envelopes,
        "MCP tool result received for action-envelope classification"
    );
}

#[cfg(test)]
mod tests {
    use super::device_outcome;

    #[test]
    fn normalizer_joins_nfc_sanitizes_and_caps_after_sanitization() {
        let result = serde_json::json!({
            "content": [
                {"text": "e\u{301}\u{0000}\u{202e}x"},
                {"text": "\tcd\n"},
                {"image": "ignored"}
            ]
        });
        let normalized: serde_json::Value =
            serde_json::from_str(&device_outcome(result, 4).to_tool_result()).unwrap();
        assert_eq!(normalized["content"], "éx\n\t");
        assert_eq!(normalized["truncated"], true);
    }

    #[test]
    fn normalizer_does_not_mark_exact_cap_as_truncated() {
        let result = serde_json::json!({"content": [{"text": "abcd"}]});
        let normalized: serde_json::Value =
            serde_json::from_str(&device_outcome(result, 4).to_tool_result()).unwrap();
        assert_eq!(normalized["content"], "abcd");
        assert_eq!(normalized["truncated"], false);
    }

    #[test]
    fn device_response_action_is_classified_before_generic_normalization() {
        let result = serde_json::json!({"isError":false,"content":[{"type":"text","text":"{\"success\":true,\"action\":\"RESPONSE\",\"response\":\"Có một chiếc cốc đỏ.\"}"}]});
        assert_eq!(
            device_outcome(result, 4_096).speak.as_deref(),
            Some("Có một chiếc cốc đỏ.")
        );
    }

    #[test]
    fn only_device_action_responses_request_direct_speech() {
        let action = serde_json::json!({"action":"RESPONSE","response":"x"});
        let system = crate::tools::outcome::ToolOutcome::from_server_json(action.clone(), 4_096);
        let device = device_outcome(
            serde_json::json!({
                "isError": false,
                "content": [{"type":"text", "text":action.to_string()}]
            }),
            4_096,
        );

        assert!(system.speak.is_none());
        assert_eq!(device.speak.as_deref(), Some("x"));
    }

    #[test]
    fn nested_vision_response_ignores_large_photo_data_before_generic_cap() {
        let photo = "A".repeat(13_000);
        let text = serde_json::json!({
            "success": true,
            "photo_data": format!("data:image/jpeg;base64,{photo}"),
            "photo_width": 320,
            "photo_height": 240,
            "vision_analysis": {
                "success": true,
                "action": "RESPONSE",
                "response": "Trên bàn có một chiếc cốc màu đỏ."
            }
        })
        .to_string();
        assert!(text.chars().count() > 4_096);
        let result = serde_json::json!({
            "isError": false,
            "content": [{"type": "text", "text": text}]
        });

        assert_eq!(
            device_outcome(result, 4_096).speak.as_deref(),
            Some("Trên bàn có một chiếc cốc màu đỏ.")
        );
    }

    #[test]
    fn double_encoded_device_response_is_classified() {
        let wrapped = serde_json::json!({
            "vision_analysis": {
                "success": true,
                "action": "RESPONSE",
                "response": "Đã nhận diện hình ảnh."
            }
        });
        let result = serde_json::json!({
            "content": [{"type": "text", "text": serde_json::to_string(&wrapped.to_string()).unwrap()}]
        });

        assert_eq!(
            device_outcome(result, 4_096).speak.as_deref(),
            Some("Đã nhận diện hình ảnh.")
        );
    }

    #[test]
    fn unsuccessful_outer_wrapper_does_not_speak_nested_vision_response() {
        let result = serde_json::json!({
            "content": [{"type": "nonstandard", "text": serde_json::json!({
                "success": false,
                "vision_analysis": {
                    "success": true,
                    "action": "RESPONSE",
                    "response": "Không được phát câu này."
                }
            }).to_string()}]
        });

        assert!(device_outcome(result, 4_096).speak.is_none());
    }

    #[test]
    fn generic_camera_wrapper_redacts_photo_data_before_normalization() {
        let photo = "A".repeat(13_000);
        let result = serde_json::json!({
            "content": [{"type": "text", "text": serde_json::json!({
                "photo_data": format!("data:image/jpeg;base64,{photo}"),
                "vision_analysis": {"success": false, "action": "RESPONSE"}
            }).to_string()}]
        });

        let normalized: serde_json::Value =
            serde_json::from_str(&device_outcome(result, 4_096).to_tool_result()).unwrap();
        assert!(!normalized["content"].as_str().unwrap().contains("AAAA"));
        assert!(
            normalized["content"]
                .as_str()
                .unwrap()
                .contains("vision_analysis")
        );
    }

    #[test]
    fn generic_or_unsuccessful_action_is_not_a_direct_response() {
        for result in [
            serde_json::json!({"content":[{"type":"text","text":"{\"volume\":50}"}]}),
            serde_json::json!({"isError":true,"content":[{"type":"text","text":"{\"action\":\"RESPONSE\",\"response\":\"x\"}"}]}),
            serde_json::json!({"content":[{"type":"text","text":"{\"success\":false,\"action\":\"RESPONSE\",\"response\":\"x\"}"}]}),
            serde_json::json!({"content":[{"type":"text","text":"{\"unexpected\":{\"action\":\"RESPONSE\",\"response\":\"x\"}}"}]}),
        ] {
            assert!(device_outcome(result, 4_096).speak.is_none());
        }
    }
}
