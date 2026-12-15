use crate::providers::llm::{LlmError, LlmOutput};

use super::{GatewayHttpProvider, log_gateway_call_error};

impl GatewayHttpProvider {
    pub(super) async fn run_vision(
        &self,
        prompt: &str,
        image_bytes: &[u8],
        mime_type: &str,
    ) -> Result<LlmOutput, LlmError> {
        let options = self.call_options(&self.config, false);
        self.gateway
            .vision(
                &self.config.gateway_binding,
                prompt,
                image_bytes,
                mime_type,
                &options,
            )
            .await
            .map_err(|error| {
                log_gateway_call_error(&error);
                LlmError::from(error)
            })
    }
}
