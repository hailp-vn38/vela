//! Tool schema keywords the Codex backend answers with a 400 on every account.

use serde_json::{Map, Value};

/// Removes `uniqueItems` and the `pattern` values Codex cannot compile. Property names and literal
/// data (`default`, `enum`) are not keywords, so they stay.
pub(super) fn strip_unsupported_keywords(schema: &mut Value) {
    match schema {
        Value::Array(items) => items.iter_mut().for_each(strip_unsupported_keywords),
        Value::Object(node) => strip_node(node),
        _ => {}
    }
}

fn strip_node(node: &mut Map<String, Value>) {
    node.remove("uniqueItems");
    if node
        .get("pattern")
        .and_then(Value::as_str)
        .is_some_and(is_unsupported_pattern)
    {
        node.remove("pattern");
    }
    for (key, value) in node.iter_mut() {
        match (key.as_str(), value) {
            ("default" | "enum", _) => {}
            ("properties" | "$defs" | "definitions", Value::Object(entries)) => {
                entries.values_mut().for_each(strip_unsupported_keywords);
            }
            (_, value) => strip_unsupported_keywords(value),
        }
    }
}

/// Whether the pattern uses `\p{...}`/`\P{...}` or a lookahead/lookbehind.
fn is_unsupported_pattern(pattern: &str) -> bool {
    let mut rest = pattern;
    let mut in_class = false;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        match c {
            '\\' => {
                if rest.starts_with("p{") || rest.starts_with("P{") {
                    return true;
                }
                rest = &rest[rest.chars().next().map_or(0, char::len_utf8)..];
            }
            ']' if in_class => in_class = false,
            '[' => in_class = true,
            '(' if !in_class
                && ["?=", "?!", "?<=", "?<!"]
                    .iter()
                    .any(|look| rest.starts_with(look)) =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}

#[cfg(test)]
#[path = "codex_schema_tests.rs"]
mod tests;
