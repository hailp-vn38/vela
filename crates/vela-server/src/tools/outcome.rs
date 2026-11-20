//! Bounded outcomes for completed tool calls and source-specific failure codes.
use std::{borrow::Cow, sync::Arc};

use super::external_mcp::{ExternalMcpError, ExternalToolOutcome};

/// Origin of a source-specific tool failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolSource {
    Device,
    External,
    System,
    Knowledge,
}

impl ToolSource {
    /// Stable, low-cardinality label for telemetry.
    pub fn label(self) -> &'static str {
        match self {
            Self::Device => "device",
            Self::External => "external",
            Self::System => "system",
            Self::Knowledge => "knowledge",
        }
    }
}

/// Bounded class of a source-specific tool failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FailureClass {
    Timeout,
    Unavailable,
    Error,
    Denied,
    AuthFailed,
    InvalidResponse,
    ProtocolError,
    Cancelled,
    ReadOnly,
}

/// Failure codes shared across origins. These preserve the established ToolResult spellings
/// for input validation and bounded server output.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommonFailure {
    InvalidArguments,
    ResourceNotFound,
    ResultTooLarge,
}

/// One source/class failure or a code shared across origins, with the canonical wire spelling.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ToolFailure {
    Source {
        source: ToolSource,
        class: FailureClass,
    },
    Common(CommonFailure),
    /// Human-readable detail retained for transports that historically returned it.
    /// `code()` remains canonical and source-independent for session Tool Results.
    Message {
        failure: Box<ToolFailure>,
        message: Arc<str>,
    },
}

impl ToolFailure {
    pub const fn source(source: ToolSource, class: FailureClass) -> Self {
        Self::Source { source, class }
    }

    pub const fn common(failure: CommonFailure) -> Self {
        Self::Common(failure)
    }

    pub fn with_message(failure: Self, message: impl Into<Arc<str>>) -> Self {
        Self::Message {
            failure: Box::new(failure),
            message: message.into(),
        }
    }

    pub fn code(&self) -> &'static str {
        use FailureClass as C;
        use ToolSource as S;
        match self {
            Self::Common(CommonFailure::InvalidArguments) => "invalid_arguments",
            Self::Common(CommonFailure::ResourceNotFound) => "resource_not_found",
            Self::Common(CommonFailure::ResultTooLarge) => "tool_result_too_large",
            Self::Message { failure, .. } => failure.code(),
            Self::Source { source, class } => match (*source, *class) {
                (S::Device, C::Timeout) => "device_tool_timeout",
                (S::Device, C::Unavailable) => "device_tool_unavailable",
                (S::Device, C::Error) => "device_tool_error",
                (S::External, C::Timeout) => "external_tool_timeout",
                (S::External, C::Unavailable) => "external_tool_unavailable",
                (S::External, C::Error) => "external_tool_error",
                (S::External, C::AuthFailed) => "external_tool_auth_failed",
                (S::External, C::InvalidResponse) => "external_tool_invalid_response",
                (S::External, C::ProtocolError) => "external_tool_protocol_error",
                (S::System, C::Denied) => "system_tool_denied",
                (S::System, C::Unavailable) => "system_tool_unavailable",
                (S::System, C::Timeout) => "system_tool_timeout",
                (S::System, C::Cancelled) => "system_tool_cancelled",
                (S::Knowledge, C::Denied) => "knowledge_tool_denied",
                (S::Knowledge, C::Unavailable) => "knowledge_tool_unavailable",
                (S::Knowledge, C::Timeout) => "knowledge_tool_timeout",
                (S::Knowledge, C::Error) => "knowledge_tool_error",
                (S::Knowledge, C::Cancelled) => "knowledge_tool_cancelled",
                (S::Knowledge, C::ReadOnly) => "knowledge_tool_read_only",
                _ => "unknown_tool",
            },
        }
    }

    /// Returns preserved transport detail when available, otherwise the canonical failure code.
    pub fn message(&self) -> &str {
        match self {
            Self::Message { message, .. } => message,
            failure => failure.code(),
        }
    }

    pub fn without_message(&self) -> Self {
        match self {
            Self::Message { failure, .. } => (**failure).clone(),
            failure => failure.clone(),
        }
    }
}

impl std::fmt::Display for ToolFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

/// One completed call's result, before it is paired with its ToolCall in history.
///
/// `speak` is reserved for a source that owns direct speech, currently Device MCP and the
/// session's exit action. Server outcomes carry serialized JSON as content and never request
/// direct speech.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolOutcome {
    pub ok: bool,
    pub code: Option<Cow<'static, str>>,
    pub content: String,
    pub truncated: bool,
    pub speak: Option<String>,
}

impl ToolOutcome {
    pub fn failed(code: impl Into<Cow<'static, str>>) -> Self {
        Self {
            ok: false,
            code: Some(code.into()),
            content: String::new(),
            truncated: false,
            speak: None,
        }
    }

    pub fn failure(failure: ToolFailure) -> Self {
        Self::failed(failure.code())
    }

    /// Serializes a server-owned JSON outcome as content, clipping only the serialized content.
    pub fn from_server_json(value: serde_json::Value, max_chars: usize) -> Self {
        let serialized = value.to_string();
        let mut chars = serialized.chars();
        let content = chars.by_ref().take(max_chars).collect();
        Self {
            ok: true,
            code: None,
            content,
            truncated: chars.next().is_some(),
            speak: None,
        }
    }

    /// The only place a completed call's outcome is serialized for the model.
    pub fn to_tool_result(&self) -> String {
        serde_json::json!({
            "ok": self.ok,
            "code": self.code.as_deref(),
            "content": self.content,
            "truncated": self.truncated,
        })
        .to_string()
    }
}

impl From<Result<&ExternalToolOutcome, ExternalMcpError>> for ToolOutcome {
    fn from(outcome: Result<&ExternalToolOutcome, ExternalMcpError>) -> Self {
        match outcome {
            Ok(success) => Self {
                ok: !success.is_error,
                code: success.is_error.then_some(Cow::Borrowed(
                    ToolFailure::source(ToolSource::External, FailureClass::Error).code(),
                )),
                content: success.content.clone(),
                truncated: false,
                speak: None,
            },
            Err(error) => Self::failure(external_tool_failure(error)),
        }
    }
}

/// The bounded class one External Tool Call failure is reported and counted as.
///
/// `call_tool` produces exactly the five classes named here, and the mapping is total over the
/// whole error type, so a value can never fall through to a default spelling.  Anything else is
/// reported as a protocol fault: that is what a JSON-RPC error, or a discovery class that somehow
/// reached a call, both look like from here — a server that answered with something a call cannot
/// use.  The class names only the caller's own outcome and never where it went or what it was
/// authorized with.
pub fn external_tool_failure(error: ExternalMcpError) -> ToolFailure {
    let class = match error {
        ExternalMcpError::ToolTimeout => FailureClass::Timeout,
        ExternalMcpError::ToolUnavailable => FailureClass::Unavailable,
        ExternalMcpError::ToolAuthFailed => FailureClass::AuthFailed,
        ExternalMcpError::ToolInvalidResponse => FailureClass::InvalidResponse,
        _ => FailureClass::ProtocolError,
    };
    ToolFailure::source(ToolSource::External, class)
}

pub fn external_tool_error_class(error: ExternalMcpError) -> &'static str {
    external_tool_failure(error).code()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::limits::{ToolRoundFailure, ToolRoundLimits};
    use std::time::Duration;

    fn success(content: &str, is_error: bool) -> ExternalToolOutcome {
        ExternalToolOutcome {
            is_error,
            content: content.to_owned(),
        }
    }

    #[test]
    fn every_tool_call_failure_has_exactly_one_bounded_class() {
        let classes = [
            external_tool_error_class(ExternalMcpError::ToolTimeout),
            external_tool_error_class(ExternalMcpError::ToolUnavailable),
            external_tool_error_class(ExternalMcpError::ToolAuthFailed),
            external_tool_error_class(ExternalMcpError::ToolInvalidResponse),
            external_tool_error_class(ExternalMcpError::ToolProtocolError),
        ];
        assert_eq!(
            classes.as_slice(),
            [
                "external_tool_timeout",
                "external_tool_unavailable",
                "external_tool_auth_failed",
                "external_tool_invalid_response",
                "external_tool_protocol_error",
            ]
        );
    }

    #[test]
    fn external_and_server_failures_share_one_tool_result_shape() {
        let external = ToolOutcome::from(Err(ExternalMcpError::ToolAuthFailed)).to_tool_result();
        let server = ToolOutcome::failed("external_tool_auth_failed").to_tool_result();

        assert_eq!(external, server);
        let parsed: serde_json::Value = serde_json::from_str(&external).expect("valid JSON");
        assert_eq!(parsed["ok"], false);
        assert_eq!(parsed["code"], "external_tool_auth_failed");
        assert_eq!(parsed["content"], "");
        assert_eq!(parsed["truncated"], false);
    }

    #[test]
    fn server_json_is_bounded_and_does_not_request_direct_speech() {
        let outcome = ToolOutcome::from_server_json(
            serde_json::json!({"action":"RESPONSE","response":"x"}),
            11,
        );

        assert_eq!(outcome.speak, None);
        assert_eq!(outcome.content, r#"{"action":""#);
        assert!(outcome.truncated);
    }

    /// A remote authentication refusal is a fact about one call.  It must not become a secret
    /// refresh, a catalog mutation or a session close, and the result says only the class.
    #[test]
    fn a_remote_refusal_carries_its_class_and_nothing_else() {
        let content = ToolOutcome::from(Err(ExternalMcpError::ToolAuthFailed)).to_tool_result();
        let parsed: serde_json::Value = serde_json::from_str(&content).expect("valid JSON");
        assert_eq!(parsed["ok"], false);
        assert_eq!(parsed["code"], "external_tool_auth_failed");
        assert_eq!(parsed["content"], "");
        assert_eq!(parsed["truncated"], false);
        for forbidden in [
            "401",
            "403",
            "http",
            "mcp.internal.test",
            "bearer",
            "token",
            "args",
        ] {
            assert!(
                !content.to_lowercase().contains(forbidden),
                "{content} must not mention {forbidden}"
            );
        }
    }

    /// A success keeps the envelope a Device MCP result is normalized into, so a turn that mixed
    /// both origins still reads one shape at the continuation.
    #[test]
    fn a_success_shares_the_device_result_envelope() {
        let content = ToolOutcome::from(Ok(&success("21 degrees", false))).to_tool_result();
        let parsed: serde_json::Value = serde_json::from_str(&content).expect("valid JSON");
        assert_eq!(parsed["ok"], true);
        assert_eq!(parsed["code"], serde_json::Value::Null);
        assert_eq!(parsed["content"], "21 degrees");
        assert_eq!(parsed["truncated"], false);
    }

    /// A server that answers `isError` is a completed call that failed, so it stays on the
    /// successful path: a paired AssistantToolCall/ToolResult, not a synthetic error envelope.
    #[test]
    fn a_remote_is_error_stays_a_paired_result() {
        let content = ToolOutcome::from(Ok(&success("no such room", true))).to_tool_result();
        let parsed: serde_json::Value = serde_json::from_str(&content).expect("valid JSON");
        assert_eq!(parsed["ok"], false);
        assert_eq!(parsed["code"], "external_tool_error");
        assert_eq!(parsed["content"], "no such room");
    }

    /// The caps and the budget are turn-level failures, so none of them may be spelled as a
    /// tool result that would stand in for a call that never completed.
    #[test]
    fn a_cap_or_budget_is_reported_as_a_turn_failure_and_never_as_content() {
        assert_eq!(
            ToolRoundFailure::CallLimitExceeded.code(),
            "tool_call_limit_exceeded"
        );
        assert_eq!(
            ToolRoundFailure::RoundLimitExceeded.code(),
            "tool_round_limit_exceeded"
        );
        assert_eq!(
            ToolRoundFailure::ExecutionBudgetExceeded.code(),
            "tool_execution_budget_exceeded"
        );
        for class in [
            ToolRoundFailure::CallLimitExceeded.code(),
            ToolRoundFailure::RoundLimitExceeded.code(),
            ToolRoundFailure::ExecutionBudgetExceeded.code(),
        ] {
            assert!(
                !external_tool_error_class(ExternalMcpError::ToolTimeout).contains(class),
                "a cap must not borrow a call failure's class"
            );
        }
    }

    /// The limits a session runs under are the deployment's, taken once: nothing downstream may
    /// re-derive or re-widen them.
    #[test]
    fn tool_failure_codes_are_unique_for_each_supported_source_and_class() {
        use super::{FailureClass as C, ToolFailure, ToolSource as S};

        let cases = [
            (S::Device, C::Timeout, "device_tool_timeout"),
            (S::Device, C::Unavailable, "device_tool_unavailable"),
            (S::Device, C::Error, "device_tool_error"),
            (S::External, C::Timeout, "external_tool_timeout"),
            (S::External, C::Unavailable, "external_tool_unavailable"),
            (S::External, C::Error, "external_tool_error"),
            (S::External, C::AuthFailed, "external_tool_auth_failed"),
            (
                S::External,
                C::InvalidResponse,
                "external_tool_invalid_response",
            ),
            (
                S::External,
                C::ProtocolError,
                "external_tool_protocol_error",
            ),
            (S::System, C::Denied, "system_tool_denied"),
            (S::System, C::Unavailable, "system_tool_unavailable"),
            (S::System, C::Timeout, "system_tool_timeout"),
            (S::System, C::Cancelled, "system_tool_cancelled"),
            (S::Knowledge, C::Denied, "knowledge_tool_denied"),
            (S::Knowledge, C::Unavailable, "knowledge_tool_unavailable"),
            (S::Knowledge, C::Timeout, "knowledge_tool_timeout"),
            (S::Knowledge, C::Error, "knowledge_tool_error"),
            (S::Knowledge, C::Cancelled, "knowledge_tool_cancelled"),
            (S::Knowledge, C::ReadOnly, "knowledge_tool_read_only"),
        ];

        let codes = cases.map(|(source, class, expected)| {
            let failure = ToolFailure::source(source, class);
            assert_eq!(failure.code(), expected);
            failure.code()
        });
        for (index, code) in codes.iter().enumerate() {
            assert!(
                !codes[..index].contains(code),
                "duplicate failure code: {code}"
            );
        }
    }

    #[test]
    fn common_tool_failures_keep_their_origin_independent_codes() {
        use super::{CommonFailure as C, ToolFailure};

        let cases = [
            (C::InvalidArguments, "invalid_arguments"),
            (C::ResourceNotFound, "resource_not_found"),
            (C::ResultTooLarge, "tool_result_too_large"),
        ];
        for (failure, expected) in cases {
            assert_eq!(ToolFailure::common(failure).code(), expected);
        }
    }

    #[test]
    fn transport_detail_does_not_change_the_tool_result_code() {
        let failure = ToolFailure::with_message(
            ToolFailure::common(CommonFailure::InvalidArguments),
            "invalid_arguments: missing required field",
        );
        assert_eq!(failure.code(), "invalid_arguments");
        assert_eq!(
            failure.message(),
            "invalid_arguments: missing required field"
        );
        assert_eq!(
            ToolOutcome::failure(failure).code.as_deref(),
            Some("invalid_arguments")
        );
    }

    #[test]
    fn limits_come_from_the_validated_configuration_unchanged() {
        let config = crate::config::LlmToolsConfig {
            max_calls_per_round: 32,
            max_rounds_per_turn: 8,
            execution_budget_ms: 120_000,
        };
        assert_eq!(
            ToolRoundLimits::from_config(&config),
            ToolRoundLimits {
                max_calls_per_round: 32,
                max_rounds_per_turn: 8,
                execution_budget: Duration::from_millis(120_000),
            }
        );
        let default = ToolRoundLimits::default();
        assert_eq!(default.max_calls_per_round, 8);
        assert_eq!(default.max_rounds_per_turn, 4);
        assert_eq!(default.execution_budget, Duration::from_millis(30_000));
    }
}
