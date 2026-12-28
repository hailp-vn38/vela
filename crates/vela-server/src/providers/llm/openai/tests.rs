use std::future::IntoFuture;
use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::{Multipart, State},
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
    routing::{get, post},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use futures_util::StreamExt;
use serde_json::Value;
use url::Url;

use crate::{
    config::SecretString,
    providers::llm::{
        LLM_CAPABILITY_TAGS, LlmCapabilityTag, LlmError, LlmEvent, LlmOperation, LlmOutput,
        LlmProvider, LlmRequest, TokenUsage, ToolCall,
        openai::{config::OpenAiConfig, provider::ConfiguredOpenAiLlm},
    },
};

async fn openai_stream_fixture(sse: &'static str) -> (Vec<LlmEvent>, Value) {
    openai_stream_fixture_with(
        sse,
        OpenAiConfig {
            api_key: SecretString::new("sk-test"),
            model: "test-model".into(),
            ..OpenAiConfig::default()
        },
        None,
    )
    .await
}

async fn openai_stream_fixture_with(
    sse: &'static str,
    template: OpenAiConfig,
    generation: Option<crate::providers::llm::GenerationOverrides>,
) -> (Vec<LlmEvent>, Value) {
    let (results, body) = openai_stream_results_with(sse, template, generation).await;
    let events = results.into_iter().map(Result::unwrap).collect();
    (events, body)
}

async fn openai_stream_results(sse: &'static str) -> Vec<Result<LlmEvent, LlmError>> {
    let template = OpenAiConfig {
        api_key: SecretString::new("sk-test"),
        model: "test-model".into(),
        ..OpenAiConfig::default()
    };
    openai_stream_results_with(sse, template, None).await.0
}

async fn openai_stream_results_with(
    sse: &'static str,
    template: OpenAiConfig,
    generation: Option<crate::providers::llm::GenerationOverrides>,
) -> (Vec<Result<LlmEvent, LlmError>>, Value) {
    let captured: Arc<Mutex<Option<Value>>> = Arc::new(Mutex::new(None));
    let captured_state = Arc::clone(&captured);
    let app =
        Router::new()
            .route(
                "/v1/responses",
                post(
                    move |State(state): State<Arc<Mutex<Option<Value>>>>,
                          Json(body): Json<Value>| async move {
                        *state.lock().unwrap() = Some(body);
                        (
                            StatusCode::OK,
                            [(header::CONTENT_TYPE, "text/event-stream")],
                            sse,
                        )
                    },
                ),
            )
            .with_state(captured_state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}/v1", listener.local_addr().unwrap());
    let server =
        tokio::spawn(async move { axum::serve(listener, app).into_future().await.unwrap() });
    let config = OpenAiConfig {
        base_url: Url::parse(&base_url).unwrap(),
        ..template
    };
    let provider = ConfiguredOpenAiLlm::from_config(&config).unwrap();
    let mut stream = provider
        .stream(LlmRequest {
            messages: vec![crate::providers::llm::ChatMessage::User {
                content: "weather in Paris".into(),
            }],
            tools: vec![crate::providers::llm::ToolDefinition {
                name: "get_weather".into(),
                description: "Fetch weather".into(),
                parameters: serde_json::json!({
                    "type": "object",
                    "properties": { "city": { "type": "string" } },
                    "required": ["city"]
                }),
            }],
            generation,
            usage_source: crate::providers::llm::UsageSource::Other,
        })
        .await
        .unwrap();
    let mut events = Vec::new();
    while let Some(event) = stream.next().await {
        events.push(event);
    }
    let body = captured
        .lock()
        .unwrap()
        .clone()
        .expect("request body captured");
    server.abort();
    (events, body)
}

#[tokio::test]
async fn openai_llm_stream_emits_reported_usage_once_before_finished_without_changing_content() {
    let fixture = concat!(
        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Weather: sunny\"}\n\n",
        "data: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"id\":\"fc_1\",\"type\":\"function_call\",\"call_id\":\"call_1\",\"name\":\"get_weather\",\"arguments\":\"\"}}\n\n",
        "data: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"fc_1\",\"output_index\":0,\"delta\":\"{\\\"city\\\":\\\"Paris\\\"}\"}\n\n",
        "data: {\"type\":\"response.function_call_arguments.done\",\"item_id\":\"fc_1\",\"output_index\":0,\"arguments\":\"{\\\"city\\\":\\\"Paris\\\"}\"}\n\n",
        "data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":23,\"output_tokens\":8,\"total_tokens\":31,\"input_tokens_details\":{\"cached_tokens\":5},\"output_tokens_details\":{\"reasoning_tokens\":2}}}}\n\n"
    );
    let (events, body) = openai_stream_fixture(fixture).await;

    let usage_events: Vec<_> = events
        .iter()
        .enumerate()
        .filter_map(|(index, event)| matches!(event, LlmEvent::Usage(_)).then_some(index))
        .collect();
    assert_eq!(usage_events.len(), 1);
    let usage_index = usage_events[0];
    let finished_index = events
        .iter()
        .position(|event| matches!(event, LlmEvent::Finished))
        .unwrap();
    assert!(usage_index < finished_index);
    assert_eq!(
        events[usage_index],
        LlmEvent::Usage(TokenUsage {
            input_tokens: 23,
            output_tokens: 8,
            cached_input_tokens: Some(5),
            reasoning_tokens: Some(2),
        })
    );
    assert!(events.contains(&LlmEvent::TextDelta("Weather: sunny".into())));
    assert!(events.contains(&LlmEvent::ToolCall(ToolCall {
        id: "call_1".into(),
        name: "get_weather".into(),
        arguments: serde_json::json!({ "city": "Paris" }),
        signature: None
    })));
    assert_eq!(body["tools"][0]["name"], "get_weather");
}

#[tokio::test]
async fn openai_llm_stream_without_usage_keeps_usage_unknown() {
    let fixture = concat!(
        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Hello\"}\n\n",
        "data: {\"type\":\"response.completed\",\"response\":{}}\n\n"
    );
    let (events, _) = openai_stream_fixture(fixture).await;

    assert!(
        events
            .iter()
            .any(|event| matches!(event, LlmEvent::TextDelta(text) if text == "Hello"))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, LlmEvent::Finished))
    );
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, LlmEvent::Usage(_)))
    );
}

#[tokio::test]
async fn an_answer_cut_at_the_token_limit_still_finishes() {
    let fixture = concat!(
        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Hello\"}\n\n",
        "data: {\"type\":\"response.incomplete\",\"response\":{\"incomplete_details\":{\"reason\":\"max_output_tokens\"}}}\n\n"
    );
    let (events, _) = openai_stream_fixture(fixture).await;
    assert_eq!(events.last(), Some(&LlmEvent::Finished));
}

#[tokio::test]
async fn openai_llm_stream_without_output_fails_instead_of_finishing_empty() {
    let usage_only = concat!(
        "data: {\"type\":\"response.reasoning_text.delta\",\"delta\":\"thinking\"}\n\n",
        "data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":3,\"output_tokens\":5,\"total_tokens\":8}}}\n\n"
    );
    for (sse, expected) in [
        (
            "data: {\"type\":\"error\",\"message\":\"upstream overloaded\"}\n\n",
            LlmError::Failed,
        ),
        (
            "data: {\"type\":\"response.failed\",\"response\":{\"error\":{\"message\":\"boom\"}}}\n\n",
            LlmError::Failed,
        ),
        (usage_only, LlmError::Rejected),
    ] {
        let results = openai_stream_results(sse).await;
        assert_eq!(results.last(), Some(&Err(expected)), "sse: {sse}");
        assert!(
            !results
                .iter()
                .any(|item| matches!(item, Ok(LlmEvent::Finished))),
            "sse: {sse}"
        );
    }
}

#[tokio::test]
async fn openai_non_streaming_operations_preserve_upstream_failure_classification() {
    for (status, expected) in [
        (401, LlmError::Unauthorized),
        (403, LlmError::Unauthorized),
        (
            429,
            LlmError::RateLimited {
                retry_after_secs: Some(7),
            },
        ),
        (408, LlmError::Timeout),
        (504, LlmError::Timeout),
        (500, LlmError::Transient),
        (502, LlmError::Transient),
        (503, LlmError::Transient),
        (599, LlmError::Transient),
        (422, LlmError::Rejected),
    ] {
        let app = Router::new().fallback(move || async move {
            (
                StatusCode::from_u16(status).unwrap(),
                [(header::RETRY_AFTER, "7")],
                "private upstream error",
            )
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let config = OpenAiConfig {
            api_key: SecretString::new("sk-test"),
            base_url: Url::parse(&format!("http://{}/v1", listener.local_addr().unwrap())).unwrap(),
            model: "test".into(),
            tags: Some(
                LLM_CAPABILITY_TAGS
                    .iter()
                    .map(|tag| (*tag).to_owned())
                    .collect(),
            ),
            ..OpenAiConfig::default()
        };
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let provider = ConfiguredOpenAiLlm::from_config(&config).unwrap();
        for operation in [
            LlmOperation::Vision {
                prompt: "describe".into(),
                image_bytes: vec![1],
                mime_type: "image/png".into(),
            },
            LlmOperation::ImageGeneration {
                prompt: "cat".into(),
                width: 256,
                height: 256,
                reference_images: vec![],
                transparent_background: false,
            },
            LlmOperation::VideoGeneration {
                prompt: "cat".into(),
                width: 256,
                height: 256,
                duration_secs: 1,
                first_frame: None,
                continuation_key: None,
            },
            LlmOperation::AudioSpeech {
                text: "hello".into(),
                voice: None,
                speed: None,
            },
            LlmOperation::AudioTranscription {
                wav_bytes: vec![1],
                language: None,
            },
            LlmOperation::Embedding {
                inputs: vec!["hello".into()],
            },
        ] {
            assert_eq!(
                provider.invoke(operation).await.unwrap_err(),
                expected,
                "status {status}"
            );
        }
        server.abort();
    }
}

#[test]
fn openai_stream_classification_uses_only_structured_error_variants() {
    use super::super::classify_openai_stream_error;
    use llm::error::LLMError;
    assert_eq!(
        classify_openai_stream_error(LLMError::AuthError("secret".into())),
        LlmError::Unauthorized
    );
    for error in [
        LLMError::HttpError("429".into()),
        LLMError::ProviderError("503".into()),
        LLMError::ResponseFormatError {
            message: "401".into(),
            raw_response: "secret".into(),
        },
    ] {
        assert!(matches!(
            classify_openai_stream_error(error),
            LlmError::Failed | LlmError::Rejected
        ));
    }
}

#[tokio::test]
async fn capability_guard_rejects_untagged_operations_before_network() {
    let config = OpenAiConfig {
        api_key: SecretString::new("sk-test"),
        base_url: Url::parse("http://127.0.0.1:9/v1").unwrap(),
        model: "text-embedding-3-small".into(),
        timeout_ms: 1_000,
        tags: Some(vec!["embedding".into()]),
        ..OpenAiConfig::default()
    };
    let provider = ConfiguredOpenAiLlm::from_config(&config).unwrap();
    assert_eq!(provider.capability_tags(), &[LlmCapabilityTag::Embedding]);
    assert!(!provider.supports_tools());

    let stream_err = match provider.stream(LlmRequest::from("hello")).await {
        Ok(_) => panic!("expected UnsupportedCapability for stream on embedding-only provider"),
        Err(err) => err,
    };
    assert_eq!(stream_err, LlmError::UnsupportedCapability("chat"));

    let image_err = provider
        .invoke(LlmOperation::ImageGeneration {
            prompt: "a cat".into(),
            width: 256,
            height: 256,
            reference_images: Vec::new(),
            transparent_background: false,
        })
        .await
        .unwrap_err();
    assert_eq!(image_err, LlmError::UnsupportedCapability("image"));
}

#[tokio::test]
async fn openai_provider_executes_all_seven_capabilities_against_upstream() {
    let captured_responses_body: Arc<Mutex<Option<Value>>> = Arc::new(Mutex::new(None));
    let captured_state = Arc::clone(&captured_responses_body);

    let app = Router::new()
        .route(
            "/v1/responses",
            post(
                move |State(state): State<Arc<Mutex<Option<Value>>>>,
                      Json(body): Json<Value>| async move {
                    *state.lock().unwrap() = Some(body);
                    let sse = concat!(
                        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Reasoned \"}\n\n",
                        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"answer\"}\n\n",
                        "data: {\"type\":\"response.completed\",\"response\":{}}\n\n",
                        "data: [DONE]\n\n"
                    );
                    (
                        StatusCode::OK,
                        [(header::CONTENT_TYPE, "text/event-stream")],
                        sse,
                    )
                },
            ),
        )
        .route(
            "/v1/chat/completions",
            post(|Json(body): Json<Value>| async move {
                let image_url = body
                    .pointer("/messages/0/content/1/image_url/url")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                assert!(image_url.starts_with("data:image/png;base64,"));
                Json(serde_json::json!({
                    "choices": [{
                        "message": { "content": "Vision detected a badge" }
                    }]
                }))
            }),
        )
        .route(
            "/v1/images/generations",
            post(|Json(body): Json<Value>| async move {
                assert_eq!(body.get("size").and_then(Value::as_str), Some("512x512"));
                Json(serde_json::json!({
                    "data": [{
                        "b64_json": STANDARD.encode(b"FAKE_PNG_IMAGE")
                    }]
                }))
            }),
        )
        .route(
            "/v1/videos/generations",
            post(|Json(body): Json<Value>| async move {
                assert_eq!(body.get("size").and_then(Value::as_str), Some("1280x720"));
                assert_eq!(body.get("duration").and_then(Value::as_u64), Some(5));
                Json(serde_json::json!({
                    "data": [{
                        "b64_json": STANDARD.encode(b"FAKE_MP4_VIDEO")
                    }]
                }))
            }),
        )
        .route(
            "/v1/audio/speech",
            post(|Json(body): Json<Value>| async move {
                assert_eq!(body.get("voice").and_then(Value::as_str), Some("nova"));
                let mut headers = HeaderMap::new();
                headers.insert(header::CONTENT_TYPE, "audio/wav".parse().unwrap());
                (StatusCode::OK, headers, b"RIFF_FAKE_WAV".to_vec()).into_response()
            }),
        )
        .route(
            "/v1/audio/transcriptions",
            post(|mut multipart: Multipart| async move {
                let mut saw_file = false;
                let mut saw_lang = false;
                while let Some(field) = multipart.next_field().await.unwrap() {
                    match field.name() {
                        Some("file") => {
                            let bytes = field.bytes().await.unwrap();
                            assert_eq!(&bytes[..], b"RIFF_INPUT_WAV");
                            saw_file = true;
                        }
                        Some("language") => {
                            assert_eq!(field.text().await.unwrap(), "vi");
                            saw_lang = true;
                        }
                        _ => {}
                    }
                }
                assert!(saw_file && saw_lang);
                Json(serde_json::json!({ "text": "Xin chào thế giới" }))
            }),
        )
        .route(
            "/v1/embeddings",
            post(|Json(body): Json<Value>| async move {
                let inputs = body.get("input").and_then(Value::as_array).unwrap();
                assert_eq!(inputs.len(), 2);
                Json(serde_json::json!({
                    "data": [
                        { "embedding": [0.1, 0.2, 0.3] },
                        { "embedding": [0.4, 0.5, 0.6] }
                    ]
                }))
            }),
        )
        .with_state(captured_state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let config = OpenAiConfig {
        api_key: SecretString::new("sk-all-caps"),
        base_url: Url::parse(&format!("http://{addr}/v1")).unwrap(),
        model: "gpt-omni-test".into(),
        timeout_ms: 5_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: Some(1_024),
        context_limit_tokens: Some(128_000),
        reasoning_effort: Some("high".into()),
        temperature_percent: Some(75),
        tags: Some(
            LLM_CAPABILITY_TAGS
                .iter()
                .map(|tag| (*tag).to_owned())
                .collect(),
        ),
    };
    let provider = ConfiguredOpenAiLlm::from_config(&config).unwrap();

    // 1 & 6. Chat + Reasoning
    let chat_out = provider
        .invoke(LlmOperation::Chat {
            request: LlmRequest::from("Solve this"),
            reasoning: true,
        })
        .await
        .unwrap();
    assert_eq!(chat_out, LlmOutput::Text("Reasoned answer".into()));
    let sent_body = captured_responses_body
        .lock()
        .unwrap()
        .clone()
        .expect("responses request body captured");
    assert_eq!(
        sent_body.get("max_output_tokens").and_then(Value::as_u64),
        Some(1_024)
    );
    assert_eq!(
        sent_body
            .pointer("/reasoning/effort")
            .and_then(Value::as_str),
        Some("high")
    );
    let temp = sent_body
        .get("temperature")
        .and_then(Value::as_f64)
        .unwrap();
    assert!((temp - 0.75).abs() < 1e-4);

    // 2. Vision
    let vision_out = provider
        .invoke(LlmOperation::Vision {
            prompt: "Describe image".into(),
            image_bytes: vec![1, 2, 3, 4],
            mime_type: "image/png".into(),
        })
        .await
        .unwrap();
    assert_eq!(
        vision_out,
        LlmOutput::Text("Vision detected a badge".into())
    );

    // 3. Image Generation
    let image_out = provider
        .invoke(LlmOperation::ImageGeneration {
            prompt: "A futuristic city".into(),
            width: 512,
            height: 512,
            reference_images: Vec::new(),
            transparent_background: false,
        })
        .await
        .unwrap();
    assert_eq!(
        image_out,
        LlmOutput::single_media(b"FAKE_PNG_IMAGE".to_vec(), "image/png")
    );

    // 4. Video Generation
    let video_out = provider
        .invoke(LlmOperation::VideoGeneration {
            prompt: "Waves crashing".into(),
            width: 1280,
            height: 720,
            duration_secs: 5,
            first_frame: None,
            continuation_key: None,
        })
        .await
        .unwrap();
    assert_eq!(
        video_out,
        LlmOutput::single_media(b"FAKE_MP4_VIDEO".to_vec(), "video/mp4")
    );

    // 5a. Audio Speech (TTS)
    let speech_out = provider
        .invoke(LlmOperation::AudioSpeech {
            text: "Xin chào".into(),
            voice: Some("nova".into()),
            speed: Some(1.0),
        })
        .await
        .unwrap();
    assert_eq!(
        speech_out,
        LlmOutput::single_media(b"RIFF_FAKE_WAV".to_vec(), "audio/wav")
    );

    // 5b. Audio Transcription (STT)
    let stt_out = provider
        .invoke(LlmOperation::AudioTranscription {
            wav_bytes: b"RIFF_INPUT_WAV".to_vec(),
            language: Some("vi".into()),
        })
        .await
        .unwrap();
    assert_eq!(stt_out, LlmOutput::Text("Xin chào thế giới".into()));

    // 7. Embedding
    let emb_out = provider
        .invoke(LlmOperation::Embedding {
            inputs: vec!["first".into(), "second".into()],
        })
        .await
        .unwrap();
    assert_eq!(
        emb_out,
        LlmOutput::Embeddings {
            vectors: vec![vec![0.1, 0.2, 0.3], vec![0.4, 0.5, 0.6]],
            dimensions: 3,
        }
    );
}

#[tokio::test]
async fn video_generation_polls_async_job_status_until_completed_and_fetches_content() {
    let poll_count = Arc::new(Mutex::new(0u32));
    let poll_state = Arc::clone(&poll_count);

    let app = Router::new()
        .route(
            "/v1/videos",
            post(|Json(body): Json<Value>| async move {
                assert_eq!(body.get("model").and_then(Value::as_str), Some("sora-2"));
                assert_eq!(
                    body.get("prompt").and_then(Value::as_str),
                    Some("A drone shot over mountains")
                );
                assert_eq!(body.get("size").and_then(Value::as_str), Some("1280x720"));
                assert_eq!(body.get("seconds").and_then(Value::as_u64), Some(8));
                assert!(
                    body.get("duration").is_none(),
                    "POST /v1/videos must not send legacy duration field"
                );
                Json(serde_json::json!({
                    "id": "video_job_42",
                    "object": "video",
                    "status": "queued"
                }))
            }),
        )
        .route(
            "/v1/videos/video_job_42",
            get(move || {
                let poll_state = Arc::clone(&poll_state);
                async move {
                    let mut count = poll_state.lock().unwrap();
                    *count += 1;
                    let status = if *count < 2 {
                        "in_progress"
                    } else {
                        "completed"
                    };
                    Json(serde_json::json!({
                        "id": "video_job_42",
                        "object": "video",
                        "status": status
                    }))
                }
            }),
        )
        .route(
            "/v1/videos/video_job_42/content",
            get(|| async move {
                let mut headers = HeaderMap::new();
                headers.insert(header::CONTENT_TYPE, "video/mp4".parse().unwrap());
                (StatusCode::OK, headers, b"ASYNC_SORA_MP4_BYTES".to_vec()).into_response()
            }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let provider = ConfiguredOpenAiLlm::from_config(&OpenAiConfig {
        api_key: SecretString::new("sk-sora"),
        base_url: Url::parse(&format!("http://{addr}/v1")).unwrap(),
        model: "sora-2".into(),
        timeout_ms: 5_000,
        tags: Some(vec!["video".into()]),
        ..OpenAiConfig::default()
    })
    .unwrap();

    let video_out = provider
        .invoke(LlmOperation::VideoGeneration {
            prompt: "A drone shot over mountains".into(),
            width: 1280,
            height: 720,
            duration_secs: 8,
            first_frame: None,
            continuation_key: None,
        })
        .await
        .unwrap();

    assert_eq!(*poll_count.lock().unwrap(), 2);
    assert_eq!(
        video_out,
        LlmOutput::single_media(b"ASYNC_SORA_MP4_BYTES".to_vec(), "video/mp4")
    );
}

#[test]
fn timeout_profile_replaces_the_legacy_total_timeout() {
    let provider = ConfiguredOpenAiLlm::from_config(&OpenAiConfig {
        timeout_ms: 60_000,
        ..OpenAiConfig::default()
    })
    .unwrap();
    assert_eq!(
        provider.timeout_seconds, 630,
        "a legacy 60s timeout must resolve to the standard 10-minute total plus the safety net"
    );

    let invalid = ConfiguredOpenAiLlm::from_config(&OpenAiConfig {
        idle_ms: Some(120_000),
        max_total_ms: Some(60_000),
        ..OpenAiConfig::default()
    });
    assert!(invalid.is_err(), "idle must not exceed max_total");
}

#[tokio::test]
async fn openai_generation_overrides_are_clamped_once_in_upstream_body() {
    use crate::providers::llm::GenerationOverrides;

    let sse = concat!(
        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"ok\"}\n\n",
        "data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":1,\"output_tokens\":1,\"total_tokens\":2}}}\n\n"
    );
    let template = || OpenAiConfig {
        api_key: SecretString::new("sk-test"),
        model: "test-model".into(),
        max_tokens: Some(512),
        context_limit_tokens: Some(8_192),
        temperature_percent: Some(40),
        ..OpenAiConfig::default()
    };
    let overrides = GenerationOverrides {
        max_tokens: Some(9_999),
        temperature_percent: Some(150),
        reasoning_effort: None,
    };

    let (_, overridden) = openai_stream_fixture_with(sse, template(), Some(overrides)).await;
    // Override max_tokens bị kẹp về config; temperature theo override.
    assert_eq!(overridden["max_output_tokens"].as_u64(), Some(512));
    assert!((overridden["temperature"].as_f64().unwrap() - 1.5).abs() < 1e-6);

    let (_, plain) = openai_stream_fixture_with(sse, template(), None).await;
    // Không override: body theo config như trước.
    assert_eq!(plain["max_output_tokens"].as_u64(), Some(512));
    assert!((plain["temperature"].as_f64().unwrap() - 0.4).abs() < 1e-6);
}
