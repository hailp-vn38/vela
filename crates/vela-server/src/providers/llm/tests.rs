use futures_util::StreamExt;

use super::*;

#[tokio::test]
async fn tool_stream_intermediate_chunks_do_not_fail_the_round() {
    let chunks = vec![
        Ok(llm::chat::StreamChunk::ToolUseStart {
            index: 0,
            id: "call-1".into(),
            name: "test_set_value".into(),
        }),
        Ok(llm::chat::StreamChunk::ToolUseInputDelta {
            index: 0,
            partial_json: r#"{"value":50}"#.into(),
        }),
        Ok(llm::chat::StreamChunk::ToolUseComplete {
            index: 0,
            tool_call: llm::ToolCall {
                id: "call-1".into(),
                call_type: "function".into(),
                function: llm::FunctionCall {
                    name: "test_set_value".into(),
                    arguments: r#"{"value":50}"#.into(),
                },
            },
        }),
        Ok(llm::chat::StreamChunk::Done {
            stop_reason: "tool_use".into(),
        }),
    ];

    let events = futures_util::stream::iter(chunks)
        .filter_map(|chunk| async move { adapt_stream_chunk(chunk) })
        .collect::<Vec<_>>()
        .await;

    assert_eq!(events.len(), 2);
    assert!(matches!(
        &events[0],
        Ok(LlmEvent::ToolCall(ToolCall { id, name, arguments, .. }))
            if id == "call-1"
                && name == "test_set_value"
                && *arguments == serde_json::json!({"value": 50})
    ));
    assert!(matches!(&events[1], Ok(LlmEvent::Finished)));
}

#[test]
fn effective_generation_without_override_keeps_config() {
    assert_eq!(
        eg(Some(512), Some(8_192), Some(70), Some("low"), None),
        pool(Some(512), Some(70), Some("low".to_owned()))
    );
}

#[test]
fn c6_override_is_clamped_to_pool_bounds() {
    let overrides = GenerationOverrides {
        max_tokens: Some(9_999),
        temperature_percent: Some(350),
        reasoning_effort: Some("high".to_owned()),
    };
    // Mọi override vượt giới hạn Pool Model đều bị kẹp: max_tokens, temperature, effort hợp lệ.
    assert_eq!(
        eg(
            Some(512),
            Some(8_192),
            Some(70),
            Some("low"),
            Some(&overrides)
        ),
        pool(Some(512), Some(200), Some("high".to_owned()))
    );
    // Không override: config Pool Model giữ nguyên.
    assert_eq!(
        eg(Some(512), Some(8_192), Some(70), Some("low"), None),
        pool(Some(512), Some(70), Some("low".to_owned()))
    );
}

#[test]
fn effective_generation_clamps_max_tokens_to_pool_limits() {
    let over = |max| GenerationOverrides {
        max_tokens: Some(max),
        ..Default::default()
    };
    // Override nhỏ hơn giới hạn: giữ nguyên.
    assert_eq!(
        eg(Some(512), Some(8_192), None, None, Some(&over(100))).max_tokens,
        Some(100)
    );
    // Override lớn hơn max_tokens của Pool Model: kẹp về max_tokens.
    assert_eq!(
        eg(Some(512), Some(8_192), None, None, Some(&over(9_999))).max_tokens,
        Some(512)
    );
    // Chỉ có context limit: kẹp về context limit.
    assert_eq!(
        eg(None, Some(4_096), None, None, Some(&over(9_999))).max_tokens,
        Some(4_096)
    );
    // Pool Model không có giới hạn nào: dùng nguyên override.
    assert_eq!(
        eg(None, None, None, None, Some(&over(9_999))).max_tokens,
        Some(9_999)
    );
    // Override 0 bị nâng lên tối thiểu 1.
    assert_eq!(
        eg(Some(512), None, None, None, Some(&over(0))).max_tokens,
        Some(1)
    );
}

#[test]
fn effective_generation_clamps_temperature_and_ignores_unknown_effort() {
    let temp = |pct| GenerationOverrides {
        temperature_percent: Some(pct),
        ..Default::default()
    };
    assert_eq!(
        eg(None, None, Some(70), None, Some(&temp(350))).temperature_percent,
        Some(200)
    );
    // Không override temperature: giữ config.
    assert_eq!(
        eg(
            None,
            None,
            Some(70),
            None,
            Some(&GenerationOverrides::default())
        )
        .temperature_percent,
        Some(70)
    );
    let effort = |value: &str| GenerationOverrides {
        reasoning_effort: Some(value.to_owned()),
        ..Default::default()
    };
    // Effort lạ bị bỏ qua, giữ config.
    assert_eq!(
        eg(None, None, None, Some("low"), Some(&effort("turbo"))).reasoning_effort,
        Some("low".to_owned())
    );
    // Effort hợp lệ thay config.
    assert_eq!(
        eg(None, None, None, Some("low"), Some(&effort("high"))).reasoning_effort,
        Some("high".to_owned())
    );
}

/// Calls `effective_generation` with the pool config spelled out as separate fields.
fn eg(
    max_tokens: Option<u32>,
    context_limit_tokens: Option<u32>,
    temperature_percent: Option<u16>,
    reasoning_effort: Option<&str>,
    overrides: Option<&GenerationOverrides>,
) -> GenerationOverrides {
    effective_generation(
        pool(
            max_tokens,
            temperature_percent,
            reasoning_effort.map(str::to_owned),
        ),
        context_limit_tokens,
        overrides,
    )
}

fn pool(
    max_tokens: Option<u32>,
    temperature_percent: Option<u16>,
    reasoning_effort: Option<String>,
) -> GenerationOverrides {
    GenerationOverrides {
        max_tokens,
        temperature_percent,
        reasoning_effort,
    }
}
