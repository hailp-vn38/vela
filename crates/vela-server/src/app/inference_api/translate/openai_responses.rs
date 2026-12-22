//! OpenAI Responses wire format, stateless: `decode` for requests, `Encoder` for responses.

use super::{
    Decoded, Frame, FrameEncoder, Options, ResponseMeta, attach_signature, function_tool,
    generation_overrides, invalid, joined_text, parse_arguments, signature_of, unsupported,
};
use crate::{
    app::inference_api::error,
    providers::llm::{
        ChatMessage, LlmEvent, LlmRequest, TokenUsage, ToolCall, ToolDefinition, UsageSource,
    },
    services::inference_api::InferenceError,
};
use serde_json::{Map, Value, json};

pub(crate) fn decode(body: &Value) -> Result<Decoded, InferenceError> {
    let object = body
        .as_object()
        .ok_or(InferenceError::InvalidRequest { param: None })?;
    let model_id = object
        .get("model")
        .and_then(Value::as_str)
        .ok_or(invalid("model"))?
        .to_owned();
    reject_stateful(object)?;
    let mut messages = Vec::new();
    match object.get("instructions") {
        None | Some(Value::Null) => {}
        Some(Value::String(text)) => messages.push(ChatMessage::System {
            content: text.clone(),
        }),
        Some(_) => return Err(invalid("instructions")),
    }
    messages.extend(decode_input(object.get("input"))?);
    let mut tools = decode_tools(object.get("tools"))?;
    match object.get("tool_choice") {
        None | Some(Value::Null) => {}
        Some(Value::String(choice)) if choice == "auto" => {}
        Some(Value::String(choice)) if choice == "none" => tools.clear(),
        Some(_) => return Err(unsupported("unsupported_parameter", "tool_choice")),
    }
    let max_output_tokens = object
        .get("max_output_tokens")
        .map(|value| ("max_output_tokens", value));
    let generation = generation_overrides(
        max_output_tokens,
        object.get("temperature"),
        object
            .get("reasoning")
            .and_then(|reasoning| reasoning.get("effort")),
    )?;
    let stream = match object.get("stream") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(_) => return Err(invalid("stream")),
    };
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
            include_usage: false,
        },
    })
}

/// Stored responses are not kept here. A request that asks for one is refused, not ignored.
fn reject_stateful(object: &Map<String, Value>) -> Result<(), InferenceError> {
    match object.get("previous_response_id") {
        None | Some(Value::Null) => {}
        Some(_) => return Err(unsupported("unsupported_parameter", "previous_response_id")),
    }
    match object.get("store") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => Ok(()),
        Some(Value::Bool(true)) => Err(unsupported("unsupported_parameter", "store")),
        Some(_) => Err(invalid("store")),
    }
}

/// A bare string is one user turn. An item array maps messages, function calls and their outputs.
fn decode_input(value: Option<&Value>) -> Result<Vec<ChatMessage>, InferenceError> {
    match value {
        Some(Value::String(text)) => Ok(vec![ChatMessage::User {
            content: text.clone(),
        }]),
        Some(Value::Array(items)) => {
            let mut messages: Vec<ChatMessage> = Vec::with_capacity(items.len());
            for item in items {
                match item
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("message")
                {
                    "message" => messages.push(decode_message(item)?),
                    "function_call" => {
                        let call = decode_function_call(item)?;
                        match messages.last_mut() {
                            Some(ChatMessage::AssistantToolCalls { calls }) => calls.push(call),
                            _ => {
                                messages.push(ChatMessage::AssistantToolCalls { calls: vec![call] })
                            }
                        }
                    }
                    "function_call_output" => messages.push(ChatMessage::ToolResult {
                        tool_call_id: text_field(item, "call_id")?,
                        content: text_field(item, "output")?,
                    }),
                    _ => return Err(invalid("input")),
                }
            }
            Ok(messages)
        }
        _ => Err(invalid("input")),
    }
}

fn decode_message(item: &Value) -> Result<ChatMessage, InferenceError> {
    let role = item
        .get("role")
        .and_then(Value::as_str)
        .ok_or(invalid("input"))?;
    let content = message_text(item.get("content"))?;
    match role {
        "system" | "developer" => Ok(ChatMessage::System { content }),
        "user" => Ok(ChatMessage::User { content }),
        "assistant" => Ok(ChatMessage::AssistantText { content }),
        _ => Err(invalid("input")),
    }
}

/// Plain text, or text parts (`input_text`, `output_text`) joined by newlines.
fn message_text(value: Option<&Value>) -> Result<String, InferenceError> {
    joined_text(value, &["input_text", "output_text"], "input")
}

fn decode_function_call(item: &Value) -> Result<ToolCall, InferenceError> {
    let raw = item.get("arguments").and_then(Value::as_str).unwrap_or("");
    Ok(ToolCall {
        id: text_field(item, "call_id")?,
        name: text_field(item, "name")?,
        arguments: parse_arguments(raw).ok_or(invalid("input"))?,
        signature: signature_of(item),
    })
}

fn text_field(item: &Value, key: &str) -> Result<String, InferenceError> {
    item.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or(invalid("input"))
}

/// Only function tools. Any built-in tool is refused by type.
fn decode_tools(value: Option<&Value>) -> Result<Vec<ToolDefinition>, InferenceError> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(Vec::new());
    };
    let items = value.as_array().ok_or(invalid("tools"))?;
    items
        .iter()
        .map(|tool| {
            if tool.get("type").and_then(Value::as_str) != Some("function") {
                return Err(unsupported("unsupported_tool", "tools"));
            }
            function_tool(tool)
        })
        .collect()
}

/// Turns the events of one call into Responses frames. Every frame carries `type` (the SSE
/// event name) and a `sequence_number` that counts up from 0.
pub(crate) struct Encoder {
    meta: ResponseMeta,
    started: bool,
    closed: bool,
    sequence: u64,
    /// Items completed so far, in the order they were emitted.
    output: Vec<Value>,
    /// The message item that is still receiving text.
    message: Option<OpenText>,
    usage: Option<TokenUsage>,
}

struct OpenText {
    id: String,
    index: usize,
    text: String,
}

impl Encoder {
    pub(crate) fn new(meta: ResponseMeta) -> Self {
        Self {
            meta,
            started: false,
            closed: false,
            sequence: 0,
            output: Vec::new(),
            message: None,
            usage: None,
        }
    }

    /// The response object for a non-stream answer, once the call has finished.
    pub(crate) fn into_object(mut self) -> Value {
        let _ = self.close_text();
        self.response_object("completed")
    }

    fn start(&mut self) -> Vec<Frame> {
        if self.started {
            return Vec::new();
        }
        self.started = true;
        let created = self.response_object("in_progress");
        vec![
            self.frame("response.created", json!({"response": created})),
            self.frame("response.in_progress", json!({"response": created})),
        ]
    }

    fn text_delta(&mut self, delta: String) -> Vec<Frame> {
        let mut frames = Vec::new();
        let mut open = match self.message.take() {
            Some(open) => open,
            None => {
                let open = OpenText {
                    id: new_id("msg"),
                    index: self.output.len(),
                    text: String::new(),
                };
                let item = json!({
                    "id": open.id,
                    "type": "message",
                    "status": "in_progress",
                    "role": "assistant",
                    "content": [],
                });
                frames.push(self.frame(
                    "response.output_item.added",
                    json!({"output_index": open.index, "item": item}),
                ));
                frames.push(self.frame(
                    "response.content_part.added",
                    json!({
                        "item_id": open.id,
                        "output_index": open.index,
                        "content_index": 0,
                        "part": {"type": "output_text", "text": "", "annotations": []},
                    }),
                ));
                open
            }
        };
        frames.push(self.frame(
            "response.output_text.delta",
            json!({
                "item_id": open.id,
                "output_index": open.index,
                "content_index": 0,
                "delta": &delta,
            }),
        ));
        open.text.push_str(&delta);
        self.message = Some(open);
        frames
    }

    /// Closes the open message item, if any, and records it in `output`.
    fn close_text(&mut self) -> Vec<Frame> {
        let Some(open) = self.message.take() else {
            return Vec::new();
        };
        let part = json!({"type": "output_text", "text": open.text, "annotations": []});
        let item = json!({
            "id": open.id,
            "type": "message",
            "status": "completed",
            "role": "assistant",
            "content": [part],
        });
        let frames = vec![
            self.frame(
                "response.output_text.done",
                json!({
                    "item_id": open.id,
                    "output_index": open.index,
                    "content_index": 0,
                    "text": open.text,
                }),
            ),
            self.frame(
                "response.content_part.done",
                json!({
                    "item_id": open.id,
                    "output_index": open.index,
                    "content_index": 0,
                    "part": part,
                }),
            ),
            self.frame(
                "response.output_item.done",
                json!({"output_index": open.index, "item": item}),
            ),
        ];
        self.output.push(item);
        frames
    }

    /// A whole function call. Its arguments arrive at once, so they are sent in one delta.
    fn function_call(&mut self, call: ToolCall) -> Vec<Frame> {
        let index = self.output.len();
        let item_id = new_id("fc");
        let arguments = call.arguments.to_string();
        let added = json!({
            "id": item_id,
            "type": "function_call",
            "status": "in_progress",
            "call_id": call.id,
            "name": call.name,
            "arguments": "",
        });
        let mut done = json!({
            "id": item_id,
            "type": "function_call",
            "status": "completed",
            "call_id": call.id,
            "name": call.name,
            "arguments": arguments,
        });
        attach_signature(&mut done, &call);
        let frames = vec![
            self.frame(
                "response.output_item.added",
                json!({"output_index": index, "item": added}),
            ),
            self.frame(
                "response.function_call_arguments.delta",
                json!({"item_id": item_id, "output_index": index, "delta": arguments}),
            ),
            self.frame(
                "response.function_call_arguments.done",
                json!({"item_id": item_id, "output_index": index, "arguments": arguments}),
            ),
            self.frame(
                "response.output_item.done",
                json!({"output_index": index, "item": done}),
            ),
        ];
        self.output.push(done);
        frames
    }

    fn response_object(&self, status: &str) -> Value {
        let mut object = json!({
            "id": self.meta.id,
            "object": "response",
            "created_at": self.meta.created,
            "status": status,
            "model": self.meta.model,
            "output": self.output,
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
        let mut frames = self.start();
        frames.extend(self.close_text());
        let response = self.response_object("completed");
        frames.push(self.frame("response.completed", json!({"response": response})));
        frames
    }

    fn frame(&mut self, kind: &'static str, mut body: Value) -> Frame {
        body["type"] = json!(kind);
        body["sequence_number"] = json!(self.sequence);
        self.sequence += 1;
        Frame {
            event: Some(kind),
            data: body.to_string(),
        }
    }
}

impl FrameEncoder for Encoder {
    fn push(&mut self, event: LlmEvent) -> Vec<Frame> {
        if self.closed {
            return Vec::new();
        }
        let mut frames = self.start();
        match event {
            LlmEvent::Activity => {}
            LlmEvent::TextDelta(text) => {
                if !text.is_empty() {
                    frames.extend(self.text_delta(text));
                }
            }
            LlmEvent::ToolCall(call) => {
                frames.extend(self.close_text());
                frames.extend(self.function_call(call));
            }
            LlmEvent::Usage(usage) => self.usage = Some(usage),
            LlmEvent::Finished => frames.extend(self.close()),
        }
        frames
    }

    /// Lost text of an open message item is not sent: the failed response lists only the
    /// items that completed. The status stays 200 because bytes were already sent (C3).
    fn fail(&mut self, cause: &InferenceError) -> Vec<Frame> {
        if self.closed {
            return Vec::new();
        }
        self.closed = true;
        let (_, body) = error::body(cause);
        let mut frames = self.start();
        let mut response = self.response_object("failed");
        response["error"] = json!({
            "code": body["error"]["code"],
            "message": body["error"]["message"],
        });
        frames.push(self.frame("response.failed", json!({"response": response})));
        frames
    }
}

fn new_id(prefix: &str) -> String {
    format!("{prefix}_{}", uuid::Uuid::new_v4().simple())
}

/// Same field names as Responses. A count the upstream did not report is left out, not zero.
fn usage_json(usage: &TokenUsage) -> Value {
    let mut object = json!({
        "input_tokens": usage.input_tokens,
        "output_tokens": usage.output_tokens,
        "total_tokens": usage.input_tokens + usage.output_tokens,
    });
    if let Some(cached) = usage.cached_input_tokens {
        object["input_tokens_details"] = json!({"cached_tokens": cached});
    }
    if let Some(reasoning) = usage.reasoning_tokens {
        object["output_tokens_details"] = json!({"reasoning_tokens": reasoning});
    }
    object
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{
        LlmError, LlmEvent,
        llm::{ChatMessage, TokenUsage, ToolCall, ToolDefinition},
    };
    use serde_json::json;

    fn meta() -> ResponseMeta {
        ResponseMeta {
            id: "resp_test".into(),
            created: 1_700_000_000,
            model: "openai/gpt-test".into(),
        }
    }

    fn usage(input: u64, output: u64) -> LlmEvent {
        LlmEvent::Usage(TokenUsage {
            input_tokens: input,
            output_tokens: output,
            cached_input_tokens: Some(2),
            reasoning_tokens: Some(1),
        })
    }

    fn weather_call() -> ToolCall {
        ToolCall {
            id: "call_1".into(),
            name: "get_weather".into(),
            arguments: json!({"city": "Hanoi"}),
            signature: None,
        }
    }

    /// Every event of one call, then the end of the upstream stream.
    fn stream(events: Vec<LlmEvent>) -> Vec<Frame> {
        let mut encoder = Encoder::new(meta());
        events
            .into_iter()
            .flat_map(|event| encoder.push(event))
            .collect()
    }

    fn names(frames: &[Frame]) -> Vec<&'static str> {
        frames.iter().map(|frame| frame.event.unwrap()).collect()
    }

    fn payloads(frames: &[Frame]) -> Vec<Value> {
        frames
            .iter()
            .map(|frame| serde_json::from_str(&frame.data).unwrap())
            .collect()
    }

    fn assert_sequence_numbers(frames: &[Frame]) {
        for (index, payload) in payloads(frames).iter().enumerate() {
            assert_eq!(payload["sequence_number"], json!(index));
            assert_eq!(payload["type"], json!(frames[index].event.unwrap()));
        }
    }

    /// Ids are random per encoder, so comparisons drop them.
    fn without_ids(mut item: Value) -> Value {
        if let Some(object) = item.as_object_mut() {
            object.remove("id");
        }
        item
    }

    #[test]
    fn frames_text_only_follow_the_documented_order() {
        let frames = stream(vec![
            LlmEvent::TextDelta("Hel".into()),
            LlmEvent::TextDelta("lo".into()),
            usage(7, 3),
            LlmEvent::Finished,
        ]);

        assert_eq!(
            names(&frames),
            vec![
                "response.created",
                "response.in_progress",
                "response.output_item.added",
                "response.content_part.added",
                "response.output_text.delta",
                "response.output_text.delta",
                "response.output_text.done",
                "response.content_part.done",
                "response.output_item.done",
                "response.completed",
            ]
        );
        assert_sequence_numbers(&frames);
        let completed = payloads(&frames).pop().unwrap();
        assert_eq!(completed["response"]["status"], "completed");
        assert_eq!(
            completed["response"]["output"][0]["content"][0]["text"],
            "Hello"
        );
        assert_eq!(completed["response"]["usage"]["input_tokens"], 7);
        assert_eq!(completed["response"]["usage"]["output_tokens"], 3);
        assert_eq!(
            completed["response"]["usage"]["input_tokens_details"]["cached_tokens"],
            2
        );
        assert_eq!(
            completed["response"]["usage"]["output_tokens_details"]["reasoning_tokens"],
            1
        );
    }

    #[test]
    fn frames_tool_call_only_follow_the_documented_order() {
        let frames = stream(vec![LlmEvent::ToolCall(weather_call()), LlmEvent::Finished]);

        assert_eq!(
            names(&frames),
            vec![
                "response.created",
                "response.in_progress",
                "response.output_item.added",
                "response.function_call_arguments.delta",
                "response.function_call_arguments.done",
                "response.output_item.done",
                "response.completed",
            ]
        );
        assert_sequence_numbers(&frames);
        let all = payloads(&frames);
        assert_eq!(all[2]["item"]["type"], "function_call");
        assert_eq!(all[2]["item"]["call_id"], "call_1");
        assert_eq!(all[3]["delta"], r#"{"city":"Hanoi"}"#);
        assert_eq!(all[6]["response"]["output"][0]["name"], "get_weather");
    }

    #[test]
    fn tool_call_signature_survives_the_round_trip_through_the_client() {
        let signed = ToolCall {
            signature: Some("c2ln".into()),
            ..weather_call()
        };
        let frames = stream(vec![LlmEvent::ToolCall(signed.clone()), LlmEvent::Finished]);
        let output = payloads(&frames)[6]["response"]["output"].clone();

        let decoded = decode(&json!({"model": "m", "input": output})).unwrap();
        assert_eq!(
            decoded.request.messages,
            vec![ChatMessage::AssistantToolCalls {
                calls: vec![signed]
            }]
        );
    }

    #[test]
    fn frames_text_then_tool_call_close_the_message_before_the_call() {
        let frames = stream(vec![
            LlmEvent::TextDelta("Let me check".into()),
            LlmEvent::ToolCall(weather_call()),
            LlmEvent::Finished,
        ]);

        assert_eq!(
            names(&frames),
            vec![
                "response.created",
                "response.in_progress",
                "response.output_item.added",
                "response.content_part.added",
                "response.output_text.delta",
                "response.output_text.done",
                "response.content_part.done",
                "response.output_item.done",
                "response.output_item.added",
                "response.function_call_arguments.delta",
                "response.function_call_arguments.done",
                "response.output_item.done",
                "response.completed",
            ]
        );
        assert_sequence_numbers(&frames);
        let output = payloads(&frames).pop().unwrap()["response"]["output"].clone();
        assert_eq!(output[0]["type"], "message");
        assert_eq!(output[0]["content"][0]["text"], "Let me check");
        assert_eq!(output[1]["type"], "function_call");
    }

    #[test]
    fn c3_error_after_first_byte_is_a_failed_frame_with_the_error() {
        let mut encoder = Encoder::new(meta());
        let mut frames = encoder.push(LlmEvent::TextDelta("partial".into()));
        frames.extend(encoder.fail(&InferenceError::Upstream(LlmError::Transient)));

        assert_eq!(
            names(&frames),
            vec![
                "response.created",
                "response.in_progress",
                "response.output_item.added",
                "response.content_part.added",
                "response.output_text.delta",
                "response.failed",
            ]
        );
        assert_sequence_numbers(&frames);
        let failed = payloads(&frames).pop().unwrap();
        assert_eq!(failed["response"]["status"], "failed");
        assert_eq!(failed["response"]["error"]["code"], "upstream_error");
        assert!(encoder.push(LlmEvent::Finished).is_empty());
    }

    #[test]
    fn non_stream_object_matches_the_completed_response() {
        let events = || {
            vec![
                LlmEvent::TextDelta("Let me check".into()),
                LlmEvent::ToolCall(weather_call()),
                usage(7, 3),
                LlmEvent::Finished,
            ]
        };
        let frames = stream(events());
        let completed = payloads(&frames).pop().unwrap()["response"].clone();

        let mut encoder = Encoder::new(meta());
        for event in events() {
            encoder.push(event);
        }
        let object = encoder.into_object();

        assert_eq!(object["object"], "response");
        assert_eq!(object["status"], "completed");
        assert_eq!(object["usage"], completed["usage"]);
        let items = |value: &Value| -> Vec<Value> {
            value["output"]
                .as_array()
                .unwrap()
                .iter()
                .cloned()
                .map(without_ids)
                .collect()
        };
        assert_eq!(items(&object), items(&completed));
    }

    fn decode_ok(body: Value) -> Decoded {
        decode(&body).unwrap()
    }

    #[test]
    fn decode_string_input_with_instructions_puts_system_first() {
        let decoded = decode_ok(json!({
            "model": "openai/gpt-test",
            "instructions": "be brief",
            "input": "hi",
        }));

        assert_eq!(decoded.model_id, "openai/gpt-test");
        assert_eq!(
            decoded.request.messages,
            vec![
                ChatMessage::System {
                    content: "be brief".into()
                },
                ChatMessage::User {
                    content: "hi".into()
                },
            ]
        );
        assert!(!decoded.options.stream);
    }

    #[test]
    fn decode_item_array_maps_messages_and_merges_adjacent_function_calls() {
        let decoded = decode_ok(json!({
            "model": "openai/gpt-test",
            "stream": true,
            "input": [
                {"type": "message", "role": "developer", "content": "a"},
                {"type": "message", "role": "user", "content": [
                    {"type": "input_text", "text": "x"},
                    {"type": "input_text", "text": "y"}
                ]},
                {"type": "message", "role": "assistant", "content": [
                    {"type": "output_text", "text": "ok"}
                ]},
                {"type": "function_call", "call_id": "c1", "name": "get_weather", "arguments": "{\"city\":\"Hanoi\"}"},
                {"type": "function_call", "call_id": "c2", "name": "get_time", "arguments": ""},
                {"type": "function_call_output", "call_id": "c1", "output": "sunny"}
            ],
        }));

        assert!(decoded.options.stream);
        assert_eq!(
            decoded.request.messages,
            vec![
                ChatMessage::System {
                    content: "a".into()
                },
                ChatMessage::User {
                    content: "x\ny".into()
                },
                ChatMessage::AssistantText {
                    content: "ok".into()
                },
                ChatMessage::AssistantToolCalls {
                    calls: vec![
                        ToolCall {
                            id: "c1".into(),
                            name: "get_weather".into(),
                            arguments: json!({"city": "Hanoi"}),
                            signature: None
                        },
                        ToolCall {
                            id: "c2".into(),
                            name: "get_time".into(),
                            arguments: json!({}),
                            signature: None
                        },
                    ],
                },
                ChatMessage::ToolResult {
                    tool_call_id: "c1".into(),
                    content: "sunny".into()
                },
            ]
        );
    }

    #[test]
    fn decode_function_tools_map_and_builtin_tools_are_unsupported() {
        let decoded = decode_ok(json!({
            "model": "m",
            "input": "hi",
            "tools": [{"type": "function", "name": "get_weather", "description": "d",
                       "parameters": {"type": "object", "properties": {}}}],
            "max_output_tokens": 64,
            "temperature": 0.5,
            "reasoning": {"effort": "low"},
        }));
        assert_eq!(decoded.request.tools.len(), 1);
        assert_eq!(
            decoded.request.tools[0],
            ToolDefinition {
                name: "get_weather".into(),
                description: "d".into(),
                parameters: json!({"type": "object", "properties": {}}),
            }
        );
        let generation = decoded.request.generation.unwrap();
        assert_eq!(generation.max_tokens, Some(64));
        assert_eq!(generation.temperature_percent, Some(50));
        assert_eq!(generation.reasoning_effort.as_deref(), Some("low"));

        let error =
            decode(&json!({"model": "m", "input": "hi", "tools": [{"type": "web_search"}]}))
                .err()
                .unwrap();
        assert_eq!(
            error,
            InferenceError::Unsupported {
                code: "unsupported_tool",
                param: Some("tools")
            }
        );
    }

    #[test]
    fn decode_stateful_or_unsupported_input_names_the_code_and_param() {
        let cases = [
            (
                json!({"model": "m", "input": "hi", "previous_response_id": "resp_1"}),
                ("unsupported_parameter", "previous_response_id"),
            ),
            (
                json!({"model": "m", "input": "hi", "store": true}),
                ("unsupported_parameter", "store"),
            ),
            (
                json!({"model": "m", "input": [{"type": "message", "role": "user", "content": [
                    {"type": "input_image", "image_url": "https://example.test/a.png"}
                ]}]}),
                ("unsupported_content", "input"),
            ),
        ];
        for (body, (code, param)) in cases {
            let error = decode(&body).err().unwrap();
            assert_eq!(
                error,
                InferenceError::Unsupported {
                    code,
                    param: Some(param)
                },
                "body: {body}"
            );
        }
    }
}
