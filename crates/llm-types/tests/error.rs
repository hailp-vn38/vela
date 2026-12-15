use llm_types::LlmError;

#[test]
fn terminal_responses_are_acknowledged() {
    assert!(LlmError::Rejected.is_terminal_response());
    assert!(LlmError::Unauthorized.is_terminal_response());
    assert!(LlmError::Transient.is_terminal_response());
    assert!(
        LlmError::RateLimited {
            retry_after_secs: Some(5)
        }
        .is_terminal_response()
    );
    assert!(LlmError::UnsupportedCapability("vision").is_terminal_response());
}

#[test]
fn ambiguous_outcomes_are_not_terminal() {
    assert!(!LlmError::Failed.is_terminal_response());
    assert!(!LlmError::Timeout.is_terminal_response());
    assert!(!LlmError::ToolOutcomeUnknown.is_terminal_response());
}

#[test]
fn unsupported_capability_message_names_the_tag() {
    assert_eq!(
        LlmError::UnsupportedCapability("vision").to_string(),
        "LLM provider does not support capability tag `vision`"
    );
}
