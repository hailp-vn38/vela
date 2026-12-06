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
fn removes_hidden_thinking() {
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
