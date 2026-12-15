//! Maps a gateway call failure onto the `LlmError` that providers return.
use llm_types::LlmError;

use crate::{FailureKind, GatewayCallError, GatewayCallErrorKind, NoLease};

impl From<GatewayCallError> for LlmError {
    fn from(error: GatewayCallError) -> Self {
        match error.kind {
            GatewayCallErrorKind::NoLease(NoLease::CoolingDown) => LlmError::RateLimited {
                retry_after_secs: None,
            },
            GatewayCallErrorKind::NoLease(NoLease::NeedsReauth)
            | GatewayCallErrorKind::Attempt(FailureKind::Unauthorized) => LlmError::Unauthorized,
            GatewayCallErrorKind::NoLease(NoLease::Unavailable)
            | GatewayCallErrorKind::Attempt(FailureKind::Rejected)
            | GatewayCallErrorKind::Refused => LlmError::Rejected,
            GatewayCallErrorKind::Attempt(FailureKind::RateLimited { retry_after_secs }) => {
                LlmError::RateLimited { retry_after_secs }
            }
            GatewayCallErrorKind::Attempt(FailureKind::Transient) => LlmError::Transient,
            GatewayCallErrorKind::Attempt(FailureKind::Fatal) => LlmError::Failed,
        }
    }
}
