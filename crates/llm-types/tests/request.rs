use llm_types::{ChatMessage, LlmRequest, ToolCall, UsageSource};

#[test]
fn text_turn_is_one_user_message_with_other_source() {
    let request = LlmRequest::from("hello");

    assert_eq!(
        request.messages,
        vec![ChatMessage::User {
            content: "hello".to_owned()
        }]
    );
    assert!(request.tools.is_empty());
    assert!(request.generation.is_none());
    assert_eq!(request.usage_source, UsageSource::Other);
}

#[test]
fn from_string_and_str_build_the_same_request() {
    assert_eq!(LlmRequest::from(String::from("hi")), LlmRequest::from("hi"));
}

#[test]
fn with_usage_source_replaces_only_the_source() {
    let request = LlmRequest::from("hi").with_usage_source(UsageSource::Voice);

    assert_eq!(request.usage_source, UsageSource::Voice);
    assert_eq!(
        request.messages,
        vec![ChatMessage::User {
            content: "hi".to_owned()
        }]
    );
}

#[test]
fn usage_source_wire_names_round_trip() {
    let cases = [
        (UsageSource::Voice, "voice"),
        (UsageSource::Job, "job"),
        (UsageSource::WikiChat, "wiki_chat"),
        (UsageSource::Memory, "memory"),
        (UsageSource::Diagnostic, "diagnostic"),
        (UsageSource::InferenceApi, "inference_api"),
        (UsageSource::Other, "other"),
    ];
    for (source, name) in cases {
        assert_eq!(source.as_str(), name);
        assert_eq!(UsageSource::parse(name), Some(source));
        assert_eq!(
            serde_json::to_value(source).unwrap(),
            serde_json::json!(name)
        );
    }
    assert_eq!(UsageSource::parse("WIKI_CHAT"), None);
    assert_eq!(UsageSource::default(), UsageSource::Other);
}

#[test]
fn chat_message_serializes_as_externally_tagged_variant() {
    let message = ChatMessage::ToolResult {
        tool_call_id: "call-1".to_owned(),
        content: "ok".to_owned(),
    };
    let json = serde_json::json!({"ToolResult": {"tool_call_id": "call-1", "content": "ok"}});

    assert_eq!(serde_json::to_value(&message).unwrap(), json);
    assert_eq!(
        serde_json::from_value::<ChatMessage>(json).unwrap(),
        message
    );
}

#[test]
fn tool_call_round_trips_arguments_unchanged() {
    let call = ToolCall {
        id: "call-1".to_owned(),
        name: "set_value".to_owned(),
        arguments: serde_json::json!({"value": 50}),
        signature: None,
    };
    let json = serde_json::json!({
        "id": "call-1",
        "name": "set_value",
        "arguments": {"value": 50}
    });

    assert_eq!(serde_json::to_value(&call).unwrap(), json);
    assert_eq!(serde_json::from_value::<ToolCall>(json).unwrap(), call);
}
