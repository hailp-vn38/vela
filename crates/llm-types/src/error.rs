use thiserror::Error;

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum LlmError {
    #[error("the durable tool outcome needs reconciliation")]
    ToolOutcomeUnknown,
    #[error("LLM completion failed")]
    Failed,
    /// A terminal provider response definitively rejected or failed to produce usable output.
    #[error("LLM returned a terminal invalid response")]
    Rejected,
    #[error("LLM provider does not support capability tag `{0}`")]
    UnsupportedCapability(&'static str),
    #[error("LLM provider rate limited (retry_after_secs={retry_after_secs:?})")]
    RateLimited { retry_after_secs: Option<u64> },
    /// A terminal temporary upstream failure; ambiguous outcomes use Failed/Timeout instead.
    #[error("LLM provider transient upstream error")]
    Transient,
    /// The provider did not finish before its deadline; the work may still complete upstream.
    #[error("LLM operation timed out")]
    Timeout,
    #[error("LLM provider authentication failed")]
    Unauthorized,
}

impl LlmError {
    /// True when the upstream definitively answered, so no cancellation ACK is pending.
    pub fn is_terminal_response(&self) -> bool {
        matches!(
            self,
            Self::Rejected
                | Self::UnsupportedCapability(_)
                | Self::Unauthorized
                | Self::RateLimited { .. }
                | Self::Transient
        )
    }
}
