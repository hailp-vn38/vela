use futures_util::StreamExt;
use orchestrator::{
    GatewayError, ModelRequest, ModelResponse, ModelToolCall, ModelUsage, StreamEvent, StreamSink,
    strip_thinking_blocks,
};

use crate::providers::llm::{LlmEvent, TokenUsage};
use ::llm_gateway::GatewayCallStream;

use super::{observe::CallFailure, thinking::ThinkStreamFilter};

pub(super) async fn collect(
    mut wire: GatewayCallStream,
    request: &ModelRequest,
    mut deadline: tokio::time::Instant,
    sink: StreamSink<'_>,
) -> Result<(ModelResponse, Option<TokenUsage>), CallFailure> {
    let mut text = String::new();
    let mut calls = Vec::new();
    let mut reported = None;
    let mut thinking = ThinkStreamFilter::new();

    while let Some(item) = tokio::time::timeout_at(deadline, wire.events.next())
        .await
        .map_err(|_| CallFailure::timeout(GatewayError::Stalled))?
    {
        deadline = tokio::time::Instant::now() + request.limits.idle;
        let event = item.map_err(|error| {
            let mut failure = CallFailure::from(error);
            failure.detail = wire.failure_detail().or_else(|| {
                (failure.error == GatewayError::Protocol).then(|| {
                    "model response is invalid or contains malformed tool arguments".into()
                })
            });
            failure
        })?;
        match event {
            LlmEvent::Activity => sink(StreamEvent::Activity),
            LlmEvent::TextDelta(delta) => {
                let preview = thinking.push(&delta);
                if preview.is_empty() {
                    sink(StreamEvent::Activity);
                } else {
                    sink(StreamEvent::TextDelta(preview));
                }
                text.push_str(&delta);
            }
            LlmEvent::ToolCall(call) => {
                sink(StreamEvent::ToolCallReady {
                    id: call.id.clone(),
                    name: call.name.clone(),
                });
                calls.push(ModelToolCall {
                    id: call.id,
                    name: call.name,
                    arguments: call.arguments,
                    signature: call.signature,
                });
            }
            LlmEvent::Usage(usage) => {
                reported = Some(usage);
                sink(StreamEvent::Activity);
            }
            LlmEvent::Finished => {
                let tail = thinking.flush();
                if !tail.is_empty() {
                    sink(StreamEvent::TextDelta(tail));
                }
                let text = strip_thinking_blocks(&text);
                if text.trim().is_empty() && calls.is_empty() {
                    return Err(CallFailure::protocol(
                        "model finished with empty text and no tool calls",
                    ));
                }
                let mut response = ModelResponse {
                    text,
                    finish_reason: if calls.is_empty() {
                        "stop"
                    } else {
                        "tool_calls"
                    }
                    .to_owned(),
                    tool_calls: calls,
                    usage: None,
                };
                let usage = reported
                    .as_ref()
                    .map(|usage| ModelUsage::new(usage.input_tokens, usage.output_tokens));
                response.usage = Some(ModelUsage::or_estimated(usage, request, &response));
                return Ok((response, reported));
            }
        }
    }
    Err(CallFailure::protocol(
        "model stream closed before its completion event",
    ))
}
