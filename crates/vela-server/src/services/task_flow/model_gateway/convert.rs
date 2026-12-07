use orchestrator::{ModelRequest, ModelRole, ReasoningEffort};

use crate::providers::llm::{
    ChatMessage, GenerationOverrides, LlmRequest, ToolCall, ToolDefinition, UsageSource,
};

pub(super) fn llm_request(request: &ModelRequest, current_date: bool) -> LlmRequest {
    let mut messages = Vec::with_capacity(request.messages.len() + 1);
    if !request.system.trim().is_empty() {
        messages.push(ChatMessage::System {
            content: if current_date {
                system_with_current_date(&request.system, &chrono::Local::now().fixed_offset())
            } else {
                request.system.clone()
            },
        });
    }
    for message in &request.messages {
        match message.role {
            ModelRole::User => messages.push(ChatMessage::User {
                content: message.text.clone(),
            }),
            ModelRole::Assistant => {
                if message.tool_calls.is_empty() || !message.text.trim().is_empty() {
                    messages.push(ChatMessage::AssistantText {
                        content: message.text.clone(),
                    });
                }
                if !message.tool_calls.is_empty() {
                    messages.push(ChatMessage::AssistantToolCalls {
                        calls: message
                            .tool_calls
                            .iter()
                            .map(|call| ToolCall {
                                id: call.id.clone(),
                                name: call.name.clone(),
                                arguments: call.arguments.clone(),
                            })
                            .collect(),
                    });
                }
            }
            ModelRole::Tool => messages.push(ChatMessage::ToolResult {
                tool_call_id: message.tool_call_id.clone().unwrap_or_default(),
                content: message.text.clone(),
            }),
        }
    }
    LlmRequest {
        messages,
        tools: request
            .tools
            .iter()
            .map(|tool| ToolDefinition {
                name: tool.name.clone(),
                description: tool.description.clone(),
                parameters: tool.input_schema.clone(),
            })
            .collect(),
        generation: Some(GenerationOverrides {
            max_tokens: request.params.max_output_tokens,
            temperature_percent: request
                .params
                .temperature
                .map(|temperature| (temperature.clamp(0.0, 2.0) * 100.0).round() as u16),
            reasoning_effort: request.params.reasoning_effort.map(|effort| {
                match effort {
                    ReasoningEffort::Low => "low",
                    ReasoningEffort::Medium => "medium",
                    ReasoningEffort::High => "high",
                }
                .to_owned()
            }),
        }),
        usage_source: UsageSource::Job,
    }
}

/// Models do not know today's date and may reject recent data as being from the future. Only the
/// date is added, so the system prompt stays byte-stable within a day for provider prompt caching.
pub(in crate::services::task_flow) fn system_with_current_date(
    system: &str,
    now: &chrono::DateTime<chrono::FixedOffset>,
) -> String {
    format!(
        "{system}\n\nCurrent date: {}",
        now.format("%Y-%m-%d (UTC%:z)")
    )
}
