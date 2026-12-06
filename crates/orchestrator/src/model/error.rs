use std::time::Duration;

/// Lỗi gateway đã sanitize: văn bản thô của provider bị bỏ (có thể echo secret).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GatewayError {
    NotConfigured,
    Auth,
    InvalidRequest,
    Provider,
    Transport,
    Timeout,
    Stalled,
    RequestLimitExceeded,
    RateLimited {
        retry_after_secs: Option<u64>,
    },
    Cancelled,
    Protocol,
    /// Provider từ chối vì prompt vượt context window trước khi sinh output.
    ContextOverflow,
    /// A trusted host reports a permanent workflow failure with static, non-sensitive text.
    HostPermanent {
        code: &'static str,
        message: &'static str,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FailureClass {
    Retryable { retry_after: Option<Duration> },
    RetryOnceThenSplit,
    NeedsUser,
    Permanent,
    Cancelled,
}

impl GatewayError {
    /// Mã ổn định ghi vào `agent_runs.error_code` (docs/18 §18.5.4).
    pub fn code(self) -> &'static str {
        match self {
            Self::NotConfigured => "MODEL_NOT_CONFIGURED",
            Self::Auth => "PROVIDER_AUTH_FAILED",
            Self::InvalidRequest => "PROVIDER_INVALID_REQUEST",
            Self::Provider | Self::Transport => "PROVIDER_UNAVAILABLE",
            Self::Timeout => "PROVIDER_TIMEOUT",
            Self::Stalled => "PROVIDER_STALLED",
            Self::RequestLimitExceeded => "REQUEST_LIMIT_EXCEEDED",
            Self::RateLimited { .. } => "PROVIDER_RATE_LIMITED",
            Self::Cancelled => "CANCELLED",
            Self::Protocol => "PROVIDER_PROTOCOL_ERROR",
            Self::ContextOverflow => "CONTEXT_LIMIT",
            Self::HostPermanent { code, .. } => code,
        }
    }

    /// Thông điệp cố định, không chứa dữ liệu từ provider.
    pub fn message(self) -> &'static str {
        match self {
            Self::NotConfigured => "no provider/model is configured for this agent",
            Self::Auth => "the provider rejected the configured credentials",
            Self::InvalidRequest => "the provider rejected the request",
            Self::Provider => "the provider reported an error",
            Self::Transport => "could not reach the provider",
            Self::Timeout => "the provider request timed out",
            Self::Stalled => "the provider stream stalled without activity",
            Self::RequestLimitExceeded => {
                "the provider request exceeded the maximum total duration"
            }
            Self::RateLimited { .. } => "the provider rate limited the request",
            Self::Cancelled => "the request was cancelled",
            Self::Protocol => "the provider returned an unexpected response",
            Self::ContextOverflow => "the conversation exceeds the model context limit",
            Self::HostPermanent { message, .. } => message,
        }
    }

    pub(crate) fn classify(self) -> FailureClass {
        match self {
            Self::Stalled | Self::Timeout | Self::Transport | Self::Provider | Self::Protocol => {
                FailureClass::Retryable { retry_after: None }
            }
            Self::RateLimited { retry_after_secs } => FailureClass::Retryable {
                retry_after: retry_after_secs.map(Duration::from_secs),
            },
            Self::RequestLimitExceeded => FailureClass::RetryOnceThenSplit,
            Self::Auth => FailureClass::NeedsUser,
            Self::NotConfigured | Self::InvalidRequest | Self::ContextOverflow => {
                FailureClass::Permanent
            }
            Self::HostPermanent { .. } => FailureClass::Permanent,
            Self::Cancelled => FailureClass::Cancelled,
        }
    }
}
