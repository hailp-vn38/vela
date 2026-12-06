//! Technical envelope of a `subagent` call.
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SubagentInput {
    pub agent: String,
    /// Short label for UI/logs; never part of the child transcript.
    pub description: String,
    pub prompt: String,
    /// `None`: a new child; `Some`: continue an earlier child of the same parent.
    pub session_id: Option<String>,
}

impl SubagentInput {
    /// Call after `args` passed [`input_schema`].
    pub(crate) fn from_args(args: &Value) -> Self {
        let text = |k: &str| args[k].as_str().unwrap_or_default().to_owned();
        Self {
            agent: text("agent"),
            description: text("description"),
            prompt: text("prompt"),
            session_id: args["session_id"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
        }
    }
}

pub(crate) fn input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "agent": { "type": "string" },
            "description": { "type": "string" },
            "prompt": { "type": "string" },
            "session_id": { "type": ["string", "null"] }
        },
        "required": ["agent", "description", "prompt"],
        "additionalProperties": false
    })
}
