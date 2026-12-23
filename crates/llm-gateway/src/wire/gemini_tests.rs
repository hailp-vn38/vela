use serde_json::json;

use super::normalize_tool_parameters;

#[test]
fn nullable_type_unions_become_a_single_type_with_nullable() {
    let normalized = normalize_tool_parameters(&json!({
        "type": "object",
        "properties": {
            "session_id": { "type": ["string", "null"] },
            "type": { "type": "string" },
            "items": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": { "count": { "type": ["null", "integer"] } }
                }
            }
        },
        "required": ["type"]
    }));

    assert_eq!(
        normalized,
        json!({
            "type": "object",
            "properties": {
                "session_id": { "type": "string", "nullable": true },
                "type": { "type": "string" },
                "items": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": { "count": { "type": "integer", "nullable": true } }
                    }
                }
            },
            "required": ["type"]
        })
    );
}
