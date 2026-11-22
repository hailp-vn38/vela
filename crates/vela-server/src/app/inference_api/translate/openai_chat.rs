//! OpenAI Chat Completions wire format: `decode` for requests, `Encoder` for responses.

use super::{Frame, Options};
use crate::{
    app::inference_api::error,
    providers::llm::{
        ChatMessage, GenerationOverrides, LlmEvent, LlmRequest, TokenUsage, ToolCall,
        ToolDefinition, UsageSource,
    },
    services::inference_api::InferenceError,
};
use serde_json::{Map, Value, json};

pub(crate) struct Decoded {
    pub(crate) model_id: String,
    pub(crate) request: LlmRequest,
    pub(crate) options: Options,
}

/// Identity of one response, fixed when the request arrives.
pub(crate) struct ResponseMeta {
    pub(crate) id: String,
    pub(crate) created: i64,
    pub(crate) model: String,
}

fn invalid(param: &'static str) -> InferenceError {
    InferenceError::InvalidRequest { param: Some(param) }
}

fn unsupported(code: &'static str, param: &'static str) -> InferenceError {
    InferenceError::Unsupported {
        code,
        param: Some(param),
    }
}

pub(crate) fn decode(body: &Value) -> Result<Decoded, InferenceError> {
    let object = body
        .as_object()
        .ok_or(InferenceError::InvalidRequest { param: None })?;
    let model_id = object
        .get("model")
        .and_then(Value::as_str)
        .ok_or(invalid("model"))?
        .to_owned();
    let messages = decode_messages(object.get("messages"))?;
    let mut tools = decode_tools(object.get("tools"))?;
    match object.get("tool_choice") {
        None | Some(Value::Null) => {}
        Some(Value::String(choice)) if choice == "auto" => {}
        Some(Value::String(choice)) if choice == "none" => tools.clear(),
        Some(_) => return Err(unsupported("unsupported_parameter", "tool_choice")),
    }
    match object.get("n") {
        None | Some(Value::Null) => {}
        Some(value) => match value.as_u64() {
            Some(1) => {}
            Some(count) if count > 1 => return Err(unsupported("unsupported_parameter", "n")),
            _ => return Err(invalid("n")),
        },
    }
    let generation = decode_generation(object)?;
    let stream = match object.get("stream") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(_) => return Err(invalid("stream")),
    };
    let include_usage = object
        .get("stream_options")
        .and_then(|options| options.get("include_usage"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Ok(Decoded {
        model_id,
        request: LlmRequest {
            messages,
            tools,
            generation,
            usage_source: UsageSource::Other,
        },
        options: Options {
            stream,
            include_usage,
        },
    })
}

fn decode_messages(value: Option<&Value>) -> Result<Vec<ChatMessage>, InferenceError> {
    let items = value.and_then(Value::as_array).ok_or(invalid("messages"))?;
    let mut messages = Vec::with_capacity(items.len());
    for item in items {
        let role = item
            .get("role")
            .and_then(Value::as_str)
            .ok_or(invalid("messages"))?;
        match role {
            "system" | "developer" => messages.push(ChatMessage::System {
                content: text_of(item.get("content"))?,
            }),
            "user" => messages.push(ChatMessage::User {
                content: text_of(item.get("content"))?,
            }),
            "assistant" => {
                let text = match item.get("content") {
                    None | Some(Value::Null) => None,
                    other => Some(text_of(other)?),
                };
                let calls = decode_tool_calls(item.get("tool_calls"))?;
                if text.is_none() && calls.is_empty() {
                    return Err(invalid("messages"));
                }
                if let Some(content) = text.filter(|text| !text.is_empty() || calls.is_empty()) {
                    messages.push(ChatMessage::AssistantText { content });
                }
                if !calls.is_empty() {
                    messages.push(ChatMessage::AssistantToolCalls { calls });
                }
            }
            "tool" => {
                let tool_call_id = item
                    .get("tool_call_id")
                    .and_then(Value::as_str)
                    .ok_or(invalid("messages"))?
                    .to_owned();
                messages.push(ChatMessage::ToolResult {
                    tool_call_id,
                    content: text_of(item.get("content"))?,
                });
            }
            _ => return Err(invalid("messages")),
        }
    }
    Ok(messages)
}

/// Plain text, or an array of `text` parts joined by newlines. Any other part is unsupported.
fn text_of(value: Option<&Value>) -> Result<String, InferenceError> {
    match value {
        Some(Value::String(text)) => Ok(text.clone()),
        Some(Value::Array(parts)) => {
            let mut texts = Vec::with_capacity(parts.len());
            for part in parts {
                match part.get("type").and_then(Value::as_str) {
                    Some("text") => texts.push(
                        part.get("text")
                            .and_then(Value::as_str)
                            .ok_or(invalid("messages"))?,
                    ),
                    _ => return Err(unsupported("unsupported_content", "messages")),
                }
            }
            Ok(texts.join("\n"))
        }
        _ => Err(invalid("messages")),
    }
}

fn decode_tool_calls(value: Option<&Value>) -> Result<Vec<ToolCall>, InferenceError> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(Vec::new());
    };
    let items = value.as_array().ok_or(invalid("messages"))?;
    items
        .iter()
        .map(|call| {
            let id = call
                .get("id")
                .and_then(Value::as_str)
                .ok_or(invalid("messages"))?;
            let function = call.get("function").ok_or(invalid("messages"))?;
            let name = function
                .get("name")
                .and_then(Value::as_str)
                .ok_or(invalid("messages"))?;
            let raw = function
                .get("arguments")
                .and_then(Value::as_str)
                .unwrap_or("");
            let arguments = if raw.trim().is_empty() {
                json!({})
            } else {
                serde_json::from_str(raw).map_err(|_| invalid("messages"))?
            };
            Ok(ToolCall {
                id: id.to_owned(),
                name: name.to_owned(),
                arguments,
            })
        })
        .collect()
}

fn decode_tools(value: Option<&Value>) -> Result<Vec<ToolDefinition>, InferenceError> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(Vec::new());
    };
    let items = value.as_array().ok_or(invalid("tools"))?;
    items
        .iter()
        .map(|tool| {
            if tool.get("type").and_then(Value::as_str) != Some("function") {
                return Err(InferenceError::Unsupported {
                    code: "unsupported_tool",
                    param: Some("tools"),
                });
            }
            let function = tool.get("function").ok_or(invalid("tools"))?;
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
        })
        .collect()
}

fn decode_generation(
    object: &Map<String, Value>,
) -> Result<Option<GenerationOverrides>, InferenceError> {
    let (token_field, token_value) = match object.get("max_completion_tokens") {
        Some(value) if !value.is_null() => ("max_completion_tokens", Some(value)),
        _ => ("max_tokens", object.get("max_tokens")),
    };
    let max_tokens = match token_value {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_u64()
                .filter(|tokens| *tokens > 0)
                .and_then(|tokens| u32::try_from(tokens).ok())
                .ok_or(invalid(token_field))?,
        ),
    };
    let temperature_percent = match object.get("temperature") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let temperature = value
                .as_f64()
                .filter(|t| (0.0..=2.0).contains(t))
                .ok_or(invalid("temperature"))?;
            Some((temperature * 100.0).round() as u16)
        }
    };
    let reasoning_effort = match object.get("reasoning_effort") {
        None | Some(Value::Null) => None,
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

/// Turns the events of one call into Chat Completions frames (stream) or one object (no stream).
/// Both paths consume the same `push` calls, so the two shapes always carry the same content.
pub(crate) struct Encoder {
    meta: ResponseMeta,
    include_usage: bool,
    text: String,
    calls: Vec<ToolCall>,
    usage: Option<TokenUsage>,
    role_sent: bool,
    closed: bool,
}

impl Encoder {
    pub(crate) fn new(meta: ResponseMeta, opts: &Options) -> Self {
        Self {
            meta,
            include_usage: opts.include_usage,
            text: String::new(),
            calls: Vec::new(),
            usage: None,
            role_sent: false,
            closed: false,
        }
    }

    pub(crate) fn push(&mut self, event: LlmEvent) -> Vec<Frame> {
        if self.closed {
            return Vec::new();
        }
        match event {
            LlmEvent::Activity => Vec::new(),
            LlmEvent::TextDelta(text) => {
                if text.is_empty() {
                    return Vec::new();
                }
                self.text.push_str(&text);
                let delta = self.with_role(json!({"content": text}));
                vec![self.chunk(delta, Value::Null)]
            }
            LlmEvent::ToolCall(call) => {
                let delta = self.with_role(json!({"tool_calls": [{
                    "index": self.calls.len(),
                    "id": call.id,
                    "type": "function",
                    "function": {"name": call.name, "arguments": call.arguments.to_string()},
                }]}));
                self.calls.push(call);
                vec![self.chunk(delta, Value::Null)]
            }
            LlmEvent::Usage(usage) => {
                self.usage = Some(usage);
                Vec::new()
            }
            LlmEvent::Finished => self.close(),
        }
    }

    /// Ends the stream with an error frame after bytes were sent. The status was already 200.
    pub(crate) fn fail(&mut self, cause: &InferenceError) -> Vec<Frame> {
        if self.closed {
            return Vec::new();
        }
        self.closed = true;
        let (_, body) = error::body(cause);
        vec![
            Frame {
                data: body.to_string(),
            },
            done_frame(),
        ]
    }

    /// Closes a stream that ended without `Finished`. A no-op once the stream is closed.
    pub(crate) fn finish(&mut self) -> Vec<Frame> {
        self.close()
    }

    pub(crate) fn into_object(self) -> Value {
        let finish_reason = self.finish_reason();
        let content = if self.text.is_empty() && !self.calls.is_empty() {
            Value::Null
        } else {
            Value::String(self.text.clone())
        };
        let mut message = json!({"role": "assistant", "content": content});
        if !self.calls.is_empty() {
            message["tool_calls"] = Value::Array(
                self.calls
                    .iter()
                    .map(|call| {
                        json!({
                            "id": call.id,
                            "type": "function",
                            "function": {"name": call.name, "arguments": call.arguments.to_string()},
                        })
                    })
                    .collect(),
            );
        }
        let mut object = json!({
            "id": self.meta.id,
            "object": "chat.completion",
            "created": self.meta.created,
            "model": self.meta.model,
            "choices": [{"index": 0, "message": message, "finish_reason": finish_reason}],
        });
        if let Some(usage) = &self.usage {
            object["usage"] = usage_json(usage);
        }
        object
    }

    fn close(&mut self) -> Vec<Frame> {
        if self.closed {
            return Vec::new();
        }
        self.closed = true;
        let delta = self.with_role(json!({}));
        let mut frames = vec![self.chunk(delta, json!(self.finish_reason()))];
        if self.include_usage
            && let Some(usage) = &self.usage
        {
            let mut usage_chunk = self.envelope(json!([]));
            usage_chunk["usage"] = usage_json(usage);
            frames.push(Frame {
                data: usage_chunk.to_string(),
            });
        }
        frames.push(done_frame());
        frames
    }

    fn finish_reason(&self) -> &'static str {
        if self.calls.is_empty() {
            "stop"
        } else {
            "tool_calls"
        }
    }

    fn with_role(&mut self, mut delta: Value) -> Value {
        if !self.role_sent {
            self.role_sent = true;
            delta["role"] = json!("assistant");
        }
        delta
    }

    fn chunk(&self, delta: Value, finish_reason: Value) -> Frame {
        let envelope = self.envelope(json!([{
            "index": 0,
            "delta": delta,
            "finish_reason": finish_reason,
        }]));
        Frame {
            data: envelope.to_string(),
        }
    }

    fn envelope(&self, choices: Value) -> Value {
        json!({
            "id": self.meta.id,
            "object": "chat.completion.chunk",
            "created": self.meta.created,
            "model": self.meta.model,
            "choices": choices,
        })
    }
}

fn done_frame() -> Frame {
    Frame {
        data: "[DONE]".to_owned(),
    }
}

fn usage_json(usage: &TokenUsage) -> Value {
    let mut object = json!({
        "prompt_tokens": usage.input_tokens,
        "completion_tokens": usage.output_tokens,
        "total_tokens": usage.input_tokens + usage.output_tokens,
    });
    if let Some(cached) = usage.cached_input_tokens {
        object["prompt_tokens_details"] = json!({"cached_tokens": cached});
    }
    if let Some(reasoning) = usage.reasoning_tokens {
        object["completion_tokens_details"] = json!({"reasoning_tokens": reasoning});
    }
    object
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(stream: bool, include_usage: bool) -> Options {
        Options {
            stream,
            include_usage,
        }
    }

    fn meta() -> ResponseMeta {
        ResponseMeta {
            id: "chatcmpl-test".into(),
            created: 1_700_000_000,
            model: "openai/gpt-test".into(),
        }
    }

    fn data_of(frames: &[Frame]) -> Vec<Value> {
        frames
            .iter()
            .filter(|frame| frame.data != "[DONE]")
            .map(|frame| serde_json::from_str(&frame.data).unwrap())
            .collect()
    }

    fn weather_call() -> ToolCall {
        ToolCall {
            id: "call_1".into(),
            name: "get_weather".into(),
            arguments: json!({"city": "Hanoi"}),
        }
    }

    #[test]
    fn chat_decode_maps_roles_and_content_parts_to_chat_messages() {
        let decoded = decode(&json!({
            "model": "openai/gpt-test",
            "messages": [
                {"role": "system", "content": "be brief"},
                {"role": "developer", "content": [{"type": "text", "text": "a"}, {"type": "text", "text": "b"}]},
                {"role": "user", "content": "hi"},
                {"role": "assistant", "content": "calling", "tool_calls": [
                    {"id": "call_1", "type": "function", "function": {"name": "get_weather", "arguments": "{\"city\":\"Hanoi\"}"}}
                ]},
                {"role": "tool", "tool_call_id": "call_1", "content": "sunny"}
            ]
        }))
        .unwrap();

        assert_eq!(decoded.model_id, "openai/gpt-test");
        assert_eq!(
            decoded.request.messages,
            vec![
                ChatMessage::System { content: "be brief".into() },
                ChatMessage::System { content: "a\nb".into() },
                ChatMessage::User { content: "hi".into() },
                ChatMessage::AssistantText { content: "calling".into() },
                ChatMessage::AssistantToolCalls { calls: vec![weather_call()] },
                ChatMessage::ToolResult { tool_call_id: "call_1".into(), content: "sunny".into() },
            ]
        );
        assert_eq!(decoded.options, opts(false, false));
    }

    #[test]
    fn chat_decode_image_part_is_unsupported_content() {
        let error = decode(&json!({
            "model": "m",
            "messages": [{"role": "user", "content": [
                {"type": "image_url", "image_url": {"url": "https://example.test/a.png"}}
            ]}]
        }))
        .err()
        .unwrap();

        assert_eq!(
            error,
            InferenceError::Unsupported { code: "unsupported_content", param: Some("messages") }
        );
    }

    #[test]
    fn chat_decode_tool_choice_and_tools_follow_the_supported_subset() {
        let base = |tool_choice: Value| {
            json!({
                "model": "m",
                "messages": [{"role": "user", "content": "hi"}],
                "tools": [{"type": "function", "function": {"name": "get_weather"}}],
                "tool_choice": tool_choice
            })
        };

        let auto = decode(&base(json!("auto"))).unwrap();
        assert_eq!(auto.request.tools.len(), 1);
        assert_eq!(auto.request.tools[0].parameters, json!({"type": "object", "properties": {}}));

        let none = decode(&base(json!("none"))).unwrap();
        assert!(none.request.tools.is_empty());

        assert_eq!(
            decode(&base(json!({"type": "function", "function": {"name": "x"}}))).err().unwrap(),
            InferenceError::Unsupported { code: "unsupported_parameter", param: Some("tool_choice") }
        );
    }

    #[test]
    fn chat_decode_n_above_one_is_unsupported_parameter() {
        let error = decode(&json!({
            "model": "m", "n": 2, "messages": [{"role": "user", "content": "hi"}]
        }))
        .err()
        .unwrap();

        assert_eq!(
            error,
            InferenceError::Unsupported { code: "unsupported_parameter", param: Some("n") }
        );
    }

    #[test]
    fn chat_decode_prefers_max_completion_tokens_and_maps_temperature_to_percent() {
        let decoded = decode(&json!({
            "model": "m",
            "messages": [{"role": "user", "content": "hi"}],
            "max_tokens": 10,
            "max_completion_tokens": 50,
            "temperature": 0.7,
            "reasoning_effort": "low"
        }))
        .unwrap();

        assert_eq!(
            decoded.request.generation,
            Some(GenerationOverrides {
                max_tokens: Some(50),
                temperature_percent: Some(70),
                reasoning_effort: Some("low".into()),
            })
        );
    }

    #[test]
    fn chat_decode_missing_model_is_invalid_request_on_model() {
        let error = decode(&json!({"messages": [{"role": "user", "content": "hi"}]}))
            .err()
            .unwrap();

        assert_eq!(error, InferenceError::InvalidRequest { param: Some("model") });
    }

    fn sample_events() -> Vec<LlmEvent> {
        vec![
            LlmEvent::Activity,
            LlmEvent::TextDelta("Hi".into()),
            LlmEvent::ToolCall(weather_call()),
            LlmEvent::Usage(TokenUsage {
                input_tokens: 7,
                output_tokens: 3,
                cached_input_tokens: None,
                reasoning_tokens: None,
            }),
            LlmEvent::Finished,
        ]
    }

    #[test]
    fn chat_stream_frames_follow_text_tool_finish_usage_and_done() {
        let mut encoder = Encoder::new(meta(), &opts(true, true));
        let mut frames = Vec::new();
        for event in sample_events() {
            frames.extend(encoder.push(event));
        }
        frames.extend(encoder.finish());

        assert_eq!(frames.last().unwrap().data, "[DONE]");
        let chunks = data_of(&frames);
        assert_eq!(chunks.len(), 4);
        assert_eq!(chunks[0]["object"], "chat.completion.chunk");
        assert_eq!(chunks[0]["id"], "chatcmpl-test");
        assert_eq!(chunks[0]["choices"][0]["delta"], json!({"role": "assistant", "content": "Hi"}));
        assert_eq!(chunks[1]["choices"][0]["delta"]["tool_calls"][0]["index"], 0);
        assert_eq!(chunks[1]["choices"][0]["delta"]["tool_calls"][0]["id"], "call_1");
        assert_eq!(chunks[1]["choices"][0]["delta"]["tool_calls"][0]["function"]["name"], "get_weather");
        assert_eq!(chunks[2]["choices"][0]["finish_reason"], "tool_calls");
        assert_eq!(chunks[3]["choices"], json!([]));
        assert_eq!(chunks[3]["usage"]["prompt_tokens"], 7);
        assert_eq!(chunks[3]["usage"]["completion_tokens"], 3);
        assert_eq!(chunks[3]["usage"]["total_tokens"], 10);
    }

    #[test]
    fn chat_stream_omits_usage_chunk_without_include_usage() {
        let mut encoder = Encoder::new(meta(), &opts(true, false));
        let mut frames = Vec::new();
        for event in sample_events() {
            frames.extend(encoder.push(event));
        }

        let chunks = data_of(&frames);
        assert!(chunks.iter().all(|chunk| chunk.get("usage").is_none()));
        assert_eq!(chunks.last().unwrap()["choices"][0]["finish_reason"], "tool_calls");
        assert_eq!(frames.last().unwrap().data, "[DONE]");
    }

    #[test]
    fn chat_error_after_first_byte_is_error_frame_then_done() {
        let mut encoder = Encoder::new(meta(), &opts(true, false));
        let mut frames = encoder.push(LlmEvent::TextDelta("partial".into()));
        frames.extend(encoder.fail(&InferenceError::Unavailable));

        let tail = &frames[frames.len() - 2..];
        let error: Value = serde_json::from_str(&tail[0].data).unwrap();
        assert_eq!(error["error"]["code"], "model_unavailable");
        assert_eq!(tail[1].data, "[DONE]");
    }

    #[test]
    fn chat_non_stream_object_matches_stream_content() {
        let mut encoder = Encoder::new(meta(), &opts(false, true));
        for event in sample_events() {
            encoder.push(event);
        }
        let object = encoder.into_object();

        assert_eq!(object["object"], "chat.completion");
        assert_eq!(object["choices"][0]["message"]["content"], "Hi");
        assert_eq!(object["choices"][0]["message"]["tool_calls"][0]["id"], "call_1");
        assert_eq!(object["choices"][0]["message"]["tool_calls"][0]["function"]["arguments"], "{\"city\":\"Hanoi\"}");
        assert_eq!(object["choices"][0]["finish_reason"], "tool_calls");
        assert_eq!(object["usage"]["total_tokens"], 10);
    }

    #[test]
    fn chat_non_stream_without_usage_omits_usage_field() {
        let mut encoder = Encoder::new(meta(), &opts(false, false));
        encoder.push(LlmEvent::TextDelta("only text".into()));
        encoder.push(LlmEvent::Finished);
        let object = encoder.into_object();

        assert!(object.get("usage").is_none());
        assert_eq!(object["choices"][0]["finish_reason"], "stop");
        assert_eq!(object["choices"][0]["message"]["content"], "only text");
    }
}
