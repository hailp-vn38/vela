use std::future::Future;

use crate::services::llm_gateway::types::GatewayBinding;

pub use super::super::leases::{
    AttemptFailure, FailureKind, GatewayCallError, GatewayCallErrorKind, GatewayCallOk, NoLease,
};

impl super::LlmGatewayHub {
    pub async fn run<T, F, Fut>(
        &self,
        binding: &GatewayBinding,
        attempt: F,
    ) -> Result<GatewayCallOk<T>, GatewayCallError>
    where
        F: FnMut(crate::services::llm_gateway::types::GatewayLease) -> Fut,
        Fut: Future<Output = Result<T, AttemptFailure>>,
    {
        self.leases.run(binding, attempt).await
    }
}
