use llm_types::LlmOutput;

use crate::{GatewayBinding, GatewayCallError};

use super::{CallOptions, Gateway, call::VisionCall};

impl Gateway {
    /// Runs one vision call on `binding`, failing over between the accounts it resolves to.
    pub(crate) async fn vision(
        &self,
        binding: &GatewayBinding,
        prompt: &str,
        image: &[u8],
        mime: &str,
        opts: &CallOptions,
    ) -> Result<LlmOutput, GatewayCallError> {
        self.run_wire_call(
            binding,
            opts,
            false,
            &VisionCall {
                prompt,
                image,
                mime,
            },
        )
        .await
        .map(|outcome| outcome.value.0)
    }
}
