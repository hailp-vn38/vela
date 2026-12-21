//! Maps a gateway call failure onto the `LlmError` that providers return, and a provider's
//! `LlmError` back onto a gateway call failure.
use llm_types::LlmError;

use crate::{FailureKind, GatewayBinding, GatewayCallError, GatewayCallErrorKind, NoLease};

impl From<GatewayCallError> for LlmError {
    fn from(error: GatewayCallError) -> Self {
        match error.kind {
            GatewayCallErrorKind::NoLease(NoLease::CoolingDown { retry_after_secs }) => {
                LlmError::RateLimited { retry_after_secs }
            }
            GatewayCallErrorKind::NoLease(NoLease::NeedsReauth)
            | GatewayCallErrorKind::Attempt(FailureKind::Unauthorized) => LlmError::Unauthorized,
            GatewayCallErrorKind::Attempt(FailureKind::Rejected)
            | GatewayCallErrorKind::Refused => LlmError::Rejected,
            GatewayCallErrorKind::Attempt(FailureKind::RateLimited { retry_after_secs }) => {
                LlmError::RateLimited { retry_after_secs }
            }
            // No account of the binding is ready now: the provider is down, not the request wrong.
            GatewayCallErrorKind::NoLease(NoLease::Unavailable)
            | GatewayCallErrorKind::Attempt(FailureKind::Transient) => LlmError::Transient,
            GatewayCallErrorKind::Attempt(FailureKind::Fatal) => LlmError::Failed,
        }
    }
}

impl GatewayCallError {
    /// The gateway failure for an `LlmError` a provider returned on `binding`. An account binding
    /// names its account; a pool binding names none.
    pub fn from_llm_error(error: LlmError, binding: &GatewayBinding) -> Self {
        let kind = match error {
            LlmError::RateLimited { retry_after_secs } => {
                FailureKind::RateLimited { retry_after_secs }
            }
            LlmError::Unauthorized => FailureKind::Unauthorized,
            LlmError::Transient => FailureKind::Transient,
            LlmError::Rejected | LlmError::UnsupportedCapability(_) => FailureKind::Rejected,
            LlmError::ToolOutcomeUnknown | LlmError::Failed | LlmError::Timeout => {
                FailureKind::Fatal
            }
        };
        Self {
            kind: GatewayCallErrorKind::Attempt(kind),
            account_key: match binding {
                GatewayBinding::Account(account_key) => Some(account_key.clone()),
                GatewayBinding::Pool(_) => None,
            },
            detail: None,
        }
    }
}
