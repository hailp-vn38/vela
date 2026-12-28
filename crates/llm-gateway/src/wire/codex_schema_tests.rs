use serde_json::json;

use super::{is_unsupported_pattern, strip_unsupported_keywords};

#[test]
fn detects_only_the_patterns_codex_rejects() {
    for pattern in [r"^\p{L}+$", r"[\P{Cc}]", r"^(?!x)a", r"(?<=a)b", r"\\\p{L}"] {
        assert!(is_unsupported_pattern(pattern), "{pattern}");
    }
    for pattern in [
        r"^\d+$",
        r"\\p{2}",
        r"[(?=]",
        r"\(?=",
        r"(?:a|b)",
        r"(?<name>a)",
    ] {
        assert!(!is_unsupported_pattern(pattern), "{pattern}");
    }
}

#[test]
fn keeps_property_names_and_literal_data() {
    let mut schema = json!({
        "type": "object",
        "properties": {
            "pattern": { "type": "string", "pattern": "^(?=a)" },
            "uniqueItems": { "type": "array", "uniqueItems": true, "items": { "pattern": "^a$" } },
        },
        "default": { "uniqueItems": true },
        "anyOf": [{ "uniqueItems": false }],
    });
    strip_unsupported_keywords(&mut schema);
    assert_eq!(
        schema,
        json!({
            "type": "object",
            "properties": {
                "pattern": { "type": "string" },
                "uniqueItems": { "type": "array", "items": { "pattern": "^a$" } },
            },
            "default": { "uniqueItems": true },
            "anyOf": [{}],
        })
    );
}
