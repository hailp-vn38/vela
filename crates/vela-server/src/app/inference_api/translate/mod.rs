//! Pure wire translators: client JSON in, `LlmRequest` out, `LlmEvent` back to JSON frames.
//! No I/O and no async, so every rule is tested with plain values.

pub(crate) mod openai_chat;
pub(crate) mod openai_responses;
pub(crate) mod speech;

use crate::{
    providers::llm::{GenerationOverrides, LlmEvent, LlmRequest, ToolCall, ToolDefinition},
    services::inference_api::InferenceError,
};
use serde_json::{Value, json};

/// One SSE message. `event` is the `event:` line when the format uses named events; `data` is the
/// `data:` payload. The chat stream ends with a `[DONE]` payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Frame {
    pub(crate) event: Option<&'static str>,
    pub(crate) data: String,
}

/// Flags the client sent that shape the response, decided once at decode time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Options {
    pub(crate) stream: bool,
    pub(crate) include_usage: bool,
}

/// Identity of one response, fixed when the request arrives.
pub(crate) struct ResponseMeta {
    pub(crate) id: String,
    pub(crate) created: i64,
    pub(crate) model: String,
}

/// A decoded request: the Pool Model the client asked for, the call, and the response flags.
pub(crate) struct Decoded {
    pub(crate) model_id: String,
    pub(crate) request: LlmRequest,
    pub(crate) options: Options,
}

/// Turns the events of one call into frames. The shared HTTP path drives both wire formats.
pub(crate) trait FrameEncoder {
    fn push(&mut self, event: LlmEvent) -> Vec<Frame>;
    /// Ends the stream with an error after bytes were sent.
    fn fail(&mut self, cause: &InferenceError) -> Vec<Frame>;
}

/// Plain text, or an array of text parts whose `type` is one of `part_types`, joined by
/// newlines. Any other part is unsupported. `param` names the field in errors.
pub(super) fn joined_text(
    value: Option<&Value>,
    part_types: &[&str],
    param: &'static str,
) -> Result<String, InferenceError> {
    match value {
        Some(Value::String(text)) => Ok(text.clone()),
        Some(Value::Array(parts)) => {
            let mut texts = Vec::with_capacity(parts.len());
            for part in parts {
                let kind = part.get("type").and_then(Value::as_str);
                if !kind.is_some_and(|kind| part_types.contains(&kind)) {
                    return Err(unsupported("unsupported_content", param));
                }
                texts.push(
                    part.get("text")
                        .and_then(Value::as_str)
                        .ok_or(invalid(param))?,
                );
            }
            Ok(texts.join("\n"))
        }
        _ => Err(invalid(param)),
    }
}

/// A function tool from an object holding `name`, `description` and `parameters`.
pub(super) fn function_tool(function: &Value) -> Result<ToolDefinition, InferenceError> {
    let name = function
        .get("name")
        .and_then(Value::as_str)
        .ok_or(invalid("tools"))?;
    Ok(ToolDefinition {
        name: name.to_owned(),
        description: function
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        parameters: function
            .get("parameters")
            .cloned()
            .unwrap_or_else(|| json!({"type": "object", "properties": {}})),
    })
}

pub(super) fn invalid(param: &'static str) -> InferenceError {
    InferenceError::InvalidRequest { param: Some(param) }
}

pub(super) fn unsupported(code: &'static str, param: &'static str) -> InferenceError {
    InferenceError::Unsupported {
        code,
        param: Some(param),
    }
}

/// A tool call's arguments: a JSON object in text. Blank text means no arguments.
pub(super) fn parse_arguments(raw: &str) -> Option<Value> {
    if raw.trim().is_empty() {
        Some(json!({}))
    } else {
        serde_json::from_str(raw).ok()
    }
}

/// Puts a call's signature on its wire object, in the field Google's OpenAI-compatible API uses.
/// Clients that keep unknown fields send it back with the tool result.
pub(super) fn attach_signature(object: &mut Value, call: &ToolCall) {
    if let Some(signature) = &call.signature {
        object["extra_content"] = json!({"google": {"thought_signature": signature}});
    }
}

pub(super) fn signature_of(object: &Value) -> Option<String> {
    object
        .pointer("/extra_content/google/thought_signature")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// Generation overrides from the flat fields both formats share. A `max_tokens` pair carries the
/// client's field name, so a bad value is reported against it. Null means absent.
pub(super) fn generation_overrides(
    max_tokens: Option<(&'static str, &Value)>,
    temperature: Option<&Value>,
    reasoning_effort: Option<&Value>,
) -> Result<Option<GenerationOverrides>, InferenceError> {
    let max_tokens = match max_tokens {
        Some((field, value)) if !value.is_null() => Some(
            value
                .as_u64()
                .filter(|tokens| *tokens > 0)
                .and_then(|tokens| u32::try_from(tokens).ok())
                .ok_or(invalid(field))?,
        ),
        _ => None,
    };
    let temperature_percent = match temperature.filter(|value| !value.is_null()) {
        None => None,
        Some(value) => {
            let temperature = value
                .as_f64()
                .filter(|t| (0.0..=2.0).contains(t))
                .ok_or(invalid("temperature"))?;
            Some((temperature * 100.0).round() as u16)
        }
    };
    let reasoning_effort = match reasoning_effort.filter(|value| !value.is_null()) {
        None => None,
        Some(Value::String(effort)) => Some(effort.clone()),
        Some(_) => return Err(invalid("reasoning_effort")),
    };
    if max_tokens.is_none() && temperature_percent.is_none() && reasoning_effort.is_none() {
        return Ok(None);
    }
    Ok(Some(GenerationOverrides {
        max_tokens,
        temperature_percent,
        reasoning_effort,
    }))
}
