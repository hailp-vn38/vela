use orchestrator::{
    ModelMessage, ModelParams, ModelRequest, ModelResponse, ModelRole, ModelUsage,
    strip_thinking_blocks,
};

#[test]
fn model_usage_estimates_missing_values() {
    let request = ModelRequest {
        provider_id: "p".into(),
        model_id: "m".into(),
        system: "1234".into(),
        messages: vec![ModelMessage::text(ModelRole::User, "12345")],
        tools: vec![],
        params: ModelParams::default(),
        limits: Default::default(),
    };
    let response = ModelResponse {
        text: "hello".into(),
        finish_reason: "stop".into(),
        tool_calls: vec![],
        usage: None,
    };
    assert_eq!(
        ModelUsage::estimate(&request, &response),
        ModelUsage::new(3, 2)
    );
    assert_eq!(
        ModelUsage::or_estimated(
            Some(ModelUsage {
                input_tokens: Some(7),
                output_tokens: None
            }),
            &request,
            &response
        ),
        ModelUsage::new(7, 2)
    );
}

#[test]
fn strip_thinking_handles_prefilled_and_multiple_blocks() {
    assert_eq!(
        strip_thinking_blocks("prefilled reasoning\n</think>\n\nVisible output"),
        "Visible output"
    );
    assert_eq!(
        strip_thinking_blocks("Part 1 <think>hidden</think> Part 2"),
        "Part 1 Part 2"
    );
    assert_eq!(strip_thinking_blocks("<think>unclosed"), "");
}

#[test]
fn model_usage_estimates_missing_fields_and_preserves_measured_tokens() {
    let req = ModelRequest {
        provider_id: "p".into(),
        model_id: "m".into(),
        system: "abcd".repeat(10), // 40 bytes -> 10 tokens
        messages: vec![ModelMessage::text(ModelRole::User, "efgh".repeat(5))], // 20 bytes -> 5 tokens
        tools: Vec::new(),
        params: ModelParams::default(),
        limits: Default::default(),
    };
    let resp = ModelResponse {
        text: "12345678".into(), // 8 bytes -> 2 tokens
        finish_reason: "stop".into(),
        tool_calls: Vec::new(),
        usage: None,
    };

    let estimated = ModelUsage::or_estimated(None, &req, &resp);
    assert_eq!(estimated, ModelUsage::new(15, 2));
    assert_eq!(estimated.total_tokens(), 17);

    let measured = ModelUsage::or_estimated(Some(ModelUsage::new(100, 42)), &req, &resp);
    assert_eq!(measured, ModelUsage::new(100, 42));
    assert_eq!(measured.total_tokens(), 142);

    let partial = ModelUsage::or_estimated(
        Some(ModelUsage {
            input_tokens: Some(80),
            output_tokens: None,
        }),
        &req,
        &resp,
    );
    assert_eq!(partial, ModelUsage::new(80, 2));
    assert_eq!(partial.total_tokens(), 82);
}
