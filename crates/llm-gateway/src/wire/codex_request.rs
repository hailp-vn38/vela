//! Request body of a Codex Responses call, in the shape the Codex CLI sends.

use std::{
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};

use llm_types::{
    ChatMessage, LlmRequest,
    responses_input::{response_input, response_tools},
};
use serde_json::{Value, json};

use super::{codex_schema::strip_unsupported_keywords, session::conversation_digest};
use crate::gateway::CallOptions;

const DEFAULT_CODEX_INSTRUCTIONS: &str = "You are a helpful assistant.";
const EFFORT_SUFFIXES: &[&str] = &["none", "minimal", "low", "medium", "high", "xhigh"];
/// Models the backend serves over "Responses Lite": tools and instructions travel as the first
/// input items, and a header announces it.
const LITE_MODELS: &[&str] = &[
    "gpt-6.3-astra",
    "gpt-6.2-sol",
    "gpt-6.1-sol",
    "gpt-6.1-terra",
    "gpt-6-sol",
    "gpt-6-luna",
];

pub(super) fn is_lite_model(model: &str) -> bool {
    LITE_MODELS.contains(&model)
}

/// Session id sent as the `session_id` header and `prompt_cache_key`: a uuid followed by the launch
/// time in milliseconds.
pub(super) fn session_id(account_key: &str, messages: &[ChatMessage]) -> String {
    static LAUNCH_MS: OnceLock<u128> = OnceLock::new();
    let launch_ms = LAUNCH_MS.get_or_init(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_millis())
    });
    let digest = conversation_digest(account_key, messages);
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    let id = uuid::Builder::from_random_bytes(bytes).into_uuid();
    format!("{id}{launch_ms}")
}

/// Upstream model id, and the effort named by a suffix such as `-high`.
pub(super) fn normalize_codex_model(raw_model: &str) -> (String, Option<String>) {
    let mut model = raw_model.trim().to_owned();
    if let Some(stripped) = model.strip_suffix("[1m]") {
        model = stripped.to_owned();
    }
    if model != "codex-auto-review"
        && let Some(stripped) = model.strip_suffix("-review")
    {
        model = stripped.to_owned();
    }
    let mut model_effort = None;
    for level in EFFORT_SUFFIXES {
        let suffix = format!("-{level}");
        if let Some(stripped) = model.strip_suffix(&suffix)
            && !stripped.is_empty()
        {
            model = stripped.to_owned();
            model_effort = Some((*level).to_owned());
            break;
        }
    }
    (model, model_effort)
}

/// Maps an effort the model does not accept to the closest one it does.
fn supported_effort<'a>(model: &str, effort: &'a str) -> &'a str {
    let accepts_max = model.contains("gpt-6") || model.contains("gpt-5.6");
    let accepts_ultra = matches!(model, "gpt-5.6-sol" | "gpt-5.6-terra");
    match effort {
        "none" | "minimal" if is_lite_model(model) => "low",
        "ultra" if accepts_ultra => "ultra",
        "ultra" | "max" if accepts_max => "max",
        "ultra" | "max" => "xhigh",
        other => other,
    }
}

pub(super) fn build_responses_body(
    model: &str,
    model_effort: Option<&str>,
    session_id: &str,
    config: &CallOptions,
    request: &LlmRequest,
    override_input: Option<&[Value]>,
) -> Value {
    let (system_parts, mut input) = response_input(&request.messages);
    if let Some(custom_input) = override_input {
        input = custom_input.to_vec();
    }
    if input.is_empty() {
        input.push(json!({
            "type": "message",
            "role": "user",
            "content": [{ "type": "input_text", "text": "..." }],
        }));
    }
    let instructions = if system_parts.is_empty() {
        DEFAULT_CODEX_INSTRUCTIONS.to_owned()
    } else {
        system_parts.join("\n\n")
    };
    let mut tools = response_tools(&request.tools);
    for tool in &mut tools {
        strip_unsupported_keywords(&mut tool["parameters"]);
    }

    let lite = is_lite_model(model);
    let default_effort = if lite { "medium" } else { "low" };
    let effort = supported_effort(
        model,
        config
            .reasoning_effort
            .as_deref()
            .or(model_effort)
            .unwrap_or(default_effort),
    );

    let mut body = json!({
        "model": model,
        "stream": true,
        "store": false,
        "prompt_cache_key": session_id,
    });
    if lite {
        input.splice(
            0..0,
            [
                json!({ "type": "additional_tools", "role": "developer", "tools": tools }),
                json!({
                    "type": "message",
                    "role": "developer",
                    "content": [{ "type": "input_text", "text": instructions }],
                }),
            ],
        );
        body["instructions"] = json!("");
        body["tools"] = Value::Null;
        body["tool_choice"] = json!("auto");
        body["parallel_tool_calls"] = json!(false);
        body["reasoning"] = json!({ "effort": effort, "context": "all_turns" });
    } else {
        body["instructions"] = json!(instructions);
        if !tools.is_empty() {
            body["tools"] = json!(tools);
        }
        body["reasoning"] = json!({ "effort": effort, "summary": "auto" });
    }
    body["input"] = json!(input);
    if effort != "none" {
        body["include"] = json!(["reasoning.encrypted_content"]);
    }
    body
}

#[cfg(test)]
#[path = "codex_request_tests.rs"]
mod tests;
