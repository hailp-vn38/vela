use serde_json::{Value, json};

use super::{ChatMessage, TokenUsage, ToolDefinition};

pub(super) fn response_input(messages: &[ChatMessage]) -> (Vec<String>, Vec<Value>) {
    let mut system_parts = Vec::new();
    let mut input = Vec::new();

    for msg in messages {
        match msg {
            ChatMessage::System { content } => {
                if !content.trim().is_empty() {
                    system_parts.push(content.trim().to_owned());
                }
            }
            ChatMessage::User { content } => {
                input.push(json!({
                    "type": "message",
                    "role": "user",
                    "content": [{ "type": "input_text", "text": content }],
                }));
            }
            ChatMessage::AssistantText { content } => {
                input.push(json!({
                    "type": "message",
                    "role": "assistant",
                    "content": [{ "type": "output_text", "text": content }],
                }));
            }
            ChatMessage::AssistantToolCalls { calls } => {
                for c in calls {
                    let name = c.name.trim();
                    if name.is_empty() {
                        continue;
                    }
                    let call_id = if c.id.trim().is_empty() {
                        format!("call_{name}")
                    } else {
                        c.id.clone()
                    };
                    let arguments = c
                        .arguments
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| c.arguments.to_string());
                    input.push(json!({
                        "type": "function_call",
                        "call_id": call_id,
                        "name": name,
                        "arguments": arguments,
                    }));
                }
            }
            ChatMessage::ToolResult {
                tool_call_id,
                content,
            } => {
                input.push(json!({
                    "type": "function_call_output",
                    "call_id": tool_call_id,
                    "output": content,
                }));
            }
        }
    }

    (system_parts, input)
}

pub(super) fn response_tools(tools: &[ToolDefinition]) -> Vec<Value> {
    tools
        .iter()
        .filter(|t| !t.name.trim().is_empty())
        .map(|t| {
            json!({
                "type": "function",
                "name": t.name,
                "description": t.description,
                "parameters": normalize_tool_parameters(&t.parameters),
            })
        })
        .collect()
}

fn normalize_tool_parameters(params: &Value) -> Value {
    if let Some(obj) = params.as_object() {
        if obj.get("type").and_then(Value::as_str) == Some("object")
            && !obj.contains_key("properties")
        {
            let mut cloned = obj.clone();
            cloned.insert("properties".to_owned(), json!({}));
            return Value::Object(cloned);
        }
        return params.clone();
    }
    json!({
        "type": "object",
        "properties": {},
    })
}

pub(super) fn parse_response_usage(response: &Value) -> Option<TokenUsage> {
    let usage = response.get("usage")?;
    Some(TokenUsage {
        input_tokens: usage.get("input_tokens")?.as_u64()?,
        output_tokens: usage.get("output_tokens")?.as_u64()?,
        cached_input_tokens: usage
            .get("input_tokens_details")
            .and_then(|details| details.get("cached_tokens"))
            .and_then(Value::as_u64),
        reasoning_tokens: usage
            .get("output_tokens_details")
            .and_then(|details| details.get("reasoning_tokens"))
            .and_then(Value::as_u64),
    })
}
