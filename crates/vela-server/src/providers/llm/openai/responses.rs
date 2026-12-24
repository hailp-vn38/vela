//! Responses SSE translator for a single complete model turn.
use std::collections::BTreeMap;

use futures_util::{StreamExt, stream};
use serde_json::{Value, json};
use url::Url;

use llm_types::responses_input::{parse_response_usage, response_input, response_tools};

use ::llm_gateway::drain_next_sse_line;

use crate::providers::llm::{LlmError, LlmEvent, LlmEventStream, LlmRequest, ToolCall};

use super::errors::classify_status;

/// What a response cut off at its output token limit means to the caller.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Truncated {
    /// The text so far is the answer: speech keeps what it already spoke.
    Accept,
    Fail,
}

pub(crate) async fn open_turn(
    http: &reqwest::Client,
    endpoint: Url,
    api_key: &str,
    model: &str,
    request: &LlmRequest,
    truncated: Truncated,
) -> Result<LlmEventStream, LlmError> {
    let (instructions, input) = response_input(&request.messages);
    let mut body = json!({
        "model": model,
        "input": input,
        "stream": true,
        "store": false,
    });
    if !instructions.is_empty() {
        body["instructions"] = json!(instructions.join("\n\n"));
    }
    let tools = response_tools(&request.tools);
    if !tools.is_empty() {
        body["tools"] = json!(tools);
    }
    if let Some(generation) = &request.generation {
        if let Some(tokens) = generation.max_tokens {
            body["max_output_tokens"] = json!(tokens);
        }
        if let Some(temperature) = generation.temperature_percent {
            body["temperature"] = json!(f32::from(temperature) / 100.0);
        }
        if let Some(effort) = &generation.reasoning_effort {
            body["reasoning"] = json!({ "effort": effort });
        }
    }
    let response = http
        .post(endpoint)
        .bearer_auth(api_key)
        .header("Accept", "text/event-stream")
        .json(&body)
        .send()
        .await
        .map_err(http_error)?;
    if !response.status().is_success() {
        return Err(classify_status(response.status(), response.headers()));
    }

    // Own the response in the returned stream. Dropping it closes the request on cancellation.
    let events = response
        .bytes_stream()
        .scan(Parser::new(truncated), |parser, chunk| {
            futures_util::future::ready(Some(match chunk {
                Ok(bytes) => parser.push(&bytes),
                Err(error) => vec![Err(http_error(error))],
            }))
        });
    Ok(Box::pin(events.flat_map(stream::iter)))
}

fn http_error(error: reqwest::Error) -> LlmError {
    if error.is_timeout() {
        LlmError::Timeout
    } else if error.is_connect() {
        LlmError::Transient
    } else {
        LlmError::Failed
    }
}

struct Parser {
    bytes: Vec<u8>,
    tools: BTreeMap<u64, PendingTool>,
    // Responses identifies delta events by item ID and may omit their output index.
    item_indices: std::collections::HashMap<String, u64>,
    finished: bool,
    truncated: Truncated,
}

#[derive(Default)]
struct PendingTool {
    id: String,
    name: String,
    arguments: String,
}

impl Parser {
    fn new(truncated: Truncated) -> Self {
        Self {
            bytes: Vec::new(),
            tools: BTreeMap::new(),
            item_indices: std::collections::HashMap::new(),
            finished: false,
            truncated,
        }
    }

    fn push(&mut self, bytes: &[u8]) -> Vec<Result<LlmEvent, LlmError>> {
        self.bytes.extend_from_slice(bytes);
        let mut events = vec![Ok(LlmEvent::Activity)];
        while !self.finished {
            let Some(line) = drain_next_sse_line(&mut self.bytes) else {
                break;
            };
            let Some(data) = line.strip_prefix("data:").map(str::trim) else {
                continue;
            };
            if data == "[DONE]" {
                // The Responses API uses response.completed. A bare sentinel without
                // that event cannot establish that the preceding response succeeded.
                self.finished = true;
                events.push(Err(LlmError::Failed));
                break;
            }
            let parsed = serde_json::from_str(data)
                .map_err(|_| LlmError::Failed)
                .and_then(|value| self.event(&value, &mut events));
            if let Err(error) = parsed {
                self.finished = true;
                events.push(Err(error));
            }
        }
        events
    }

    fn event(
        &mut self,
        value: &Value,
        events: &mut Vec<Result<LlmEvent, LlmError>>,
    ) -> Result<(), LlmError> {
        match value.get("type").and_then(Value::as_str) {
            Some("response.output_text.delta") => {
                if let Some(text) = value.get("delta").and_then(Value::as_str)
                    && !text.is_empty()
                {
                    events.push(Ok(LlmEvent::TextDelta(text.to_owned())));
                }
            }
            Some("response.output_item.added" | "response.output_item.done") => {
                if let Some(item) = value.get("item")
                    && item.get("type").and_then(Value::as_str) == Some("function_call")
                {
                    let index = self.index(value, item.get("id"))?;
                    if let Some(id) = item.get("id").and_then(Value::as_str) {
                        self.item_indices.insert(id.to_owned(), index);
                    }
                    let pending = self.tools.entry(index).or_default();
                    if let Some(id) = item.get("call_id").and_then(Value::as_str) {
                        pending.id = id.to_owned();
                    }
                    if let Some(name) = item.get("name").and_then(Value::as_str) {
                        pending.name = name.to_owned();
                    }
                    if let Some(arguments) = item.get("arguments").and_then(Value::as_str)
                        && !arguments.is_empty()
                    {
                        pending.arguments = arguments.to_owned();
                    }
                }
            }
            Some(
                "response.function_call_arguments.delta" | "response.function_call_arguments.done",
            ) => {
                let index = self.index(value, value.get("item_id"))?;
                let pending = self.tools.entry(index).or_default();
                if let Some(delta) = value.get("delta").and_then(Value::as_str) {
                    pending.arguments.push_str(delta);
                }
                if let Some(arguments) = value.get("arguments").and_then(Value::as_str)
                    && !arguments.is_empty()
                {
                    pending.arguments = arguments.to_owned();
                }
            }
            Some("response.completed") => {
                if value
                    .pointer("/response/status")
                    .and_then(Value::as_str)
                    .is_some_and(|status| status != "completed")
                {
                    return Err(LlmError::Failed);
                }
                for (_, tool) in std::mem::take(&mut self.tools) {
                    if tool.id.is_empty() || tool.name.is_empty() {
                        return Err(LlmError::Failed);
                    }
                    let raw = tool.arguments.trim();
                    let arguments = if raw.is_empty() {
                        json!({})
                    } else {
                        serde_json::from_str(raw).map_err(|_| LlmError::Failed)?
                    };
                    events.push(Ok(LlmEvent::ToolCall(ToolCall {
                        id: tool.id,
                        name: tool.name,
                        arguments,
                        signature: None,
                    })));
                }
                if let Some(usage) = value.get("response").and_then(parse_response_usage) {
                    events.push(Ok(LlmEvent::Usage(usage)));
                }
                self.finished = true;
                events.push(Ok(LlmEvent::Finished));
            }
            // A cut-off tool call has no usable arguments, so it still fails.
            Some("response.incomplete")
                if self.truncated == Truncated::Accept
                    && self.tools.is_empty()
                    && value.pointer("/response/incomplete_details/reason")
                        == Some(&json!("max_output_tokens")) =>
            {
                if let Some(usage) = value.get("response").and_then(parse_response_usage) {
                    events.push(Ok(LlmEvent::Usage(usage)));
                }
                self.finished = true;
                events.push(Ok(LlmEvent::Finished));
            }
            Some("response.failed" | "response.incomplete" | "error") => {
                return Err(LlmError::Failed);
            }
            _ => {}
        }
        Ok(())
    }

    fn index(&self, event: &Value, item_id: Option<&Value>) -> Result<u64, LlmError> {
        event
            .get("output_index")
            .and_then(Value::as_u64)
            .or_else(|| {
                item_id
                    .and_then(Value::as_str)
                    .and_then(|id| self.item_indices.get(id).copied())
            })
            .ok_or(LlmError::Failed)
    }
}
