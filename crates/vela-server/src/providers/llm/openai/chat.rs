use futures_util::StreamExt;

use super::{provider::ConfiguredOpenAiLlm, responses};
use crate::providers::llm::{
    GenerationOverrides, LlmError, LlmEvent, LlmEventStream, LlmOutput, LlmRequest,
    collect_chat_stream, effective_generation,
};

impl ConfiguredOpenAiLlm {
    /// Opens on the provider's own HTTP client, so a turn reuses the pooled TLS connection.
    pub(super) async fn open_chat_stream(
        &self,
        mut request: LlmRequest,
        force_reasoning: bool,
    ) -> Result<LlmEventStream, LlmError> {
        let mut generation = effective_generation(
            GenerationOverrides {
                max_tokens: self.max_tokens,
                temperature_percent: self.temperature_percent,
                reasoning_effort: self.reasoning_effort.clone(),
            },
            self.context_limit_tokens,
            request.generation.as_ref(),
        );
        generation.reasoning_effort = self
            .resolved_reasoning_effort(generation.reasoning_effort.as_deref(), force_reasoning)
            .map(str::to_owned);
        request.generation = Some(generation);
        let events = responses::open_turn(
            &self.client,
            self.endpoint("responses")?,
            self.ensure_api_key()?,
            &self.model,
            &request,
            responses::Truncated::Accept,
        )
        .await?;
        // A turn that finishes without text or tool call is an upstream failure.
        let mut produced = false;
        Ok(Box::pin(events.map(move |event| match event {
            Ok(LlmEvent::Finished) if !produced => Err(LlmError::Rejected),
            event => {
                produced |= matches!(event, Ok(LlmEvent::TextDelta(_) | LlmEvent::ToolCall(_)));
                event
            }
        })))
    }

    pub(super) async fn complete_chat(
        &self,
        request: LlmRequest,
        force_reasoning: bool,
    ) -> Result<LlmOutput, LlmError> {
        let stream = self.open_chat_stream(request, force_reasoning).await?;
        collect_chat_stream(stream).await
    }
}
