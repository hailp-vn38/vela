use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolResult {
    pub tool: String,
    pub content: String,
    pub metadata: Value,
    /// The result was cut to fit the size limit.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

impl ToolResult {
    pub(super) fn new(tool: &str, content: impl Into<String>, metadata: Value) -> Self {
        Self {
            tool: tool.to_owned(),
            content: content.into(),
            metadata,
            truncated: false,
        }
    }

    /// The `{tool, content, metadata, truncated?}` object MCP clients receive.
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    /// Cut the result so its serialized form fits in `max_chars`. Bulky
    /// metadata goes first, then the content, as the old MCP host did.
    pub(super) fn bounded(self, max_chars: usize) -> Self {
        if self.to_value().to_string().len() <= max_chars {
            return self;
        }
        let tool = self.tool.clone();
        let mut value = self.to_value();
        let object = value.as_object_mut().expect("tool result is an object");
        object.insert("truncated".into(), Value::Bool(true));
        if let Some(Value::Object(metadata)) = object.get_mut("metadata") {
            for key in [
                "results",
                "tree",
                "entries",
                "backlinks",
                "outgoing_links",
                "nodes",
                "edges",
                "keys",
                "files",
            ] {
                metadata.remove(key);
            }
        }
        if value.to_string().len() > max_chars {
            cut_content(&mut value, max_chars.saturating_sub(256));
        }
        if value.to_string().len() > max_chars {
            value = json!({"tool": tool, "truncated": true, "content": "...[truncated]", "metadata": null});
        }
        serde_json::from_value(value).unwrap_or_else(|_| Self {
            tool,
            content: "...[truncated]".into(),
            metadata: Value::Null,
            truncated: true,
        })
    }
}

fn cut_content(value: &mut Value, budget: usize) {
    let Some(Value::String(content)) = value.get_mut("content") else {
        return;
    };
    let (cut, _) = json_prefix(content, budget);
    content.truncate(cut);
    content.push_str("\n...[truncated]");
}

/// The longest prefix of `text` whose JSON-escaped form fits in `budget` bytes:
/// its byte length and its escaped length.
pub(super) fn json_prefix(text: &str, budget: usize) -> (usize, usize) {
    let mut escaped_len = 0;
    for (index, character) in text.char_indices() {
        let len = match character {
            '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
            c if c < ' ' => 6,
            c => c.len_utf8(),
        };
        if escaped_len + len > budget {
            return (index, escaped_len);
        }
        escaped_len += len;
    }
    (text.len(), escaped_len)
}
