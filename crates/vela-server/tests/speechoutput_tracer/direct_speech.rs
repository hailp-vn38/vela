use super::harness::*;

async fn next_tts_json(
    socket: &mut tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
) -> serde_json::Value {
    loop {
        let frame = timeout(Duration::from_secs(2), socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        if let Message::Text(text) = frame {
            let value: serde_json::Value = serde_json::from_str(&text).unwrap();
            if value["type"] == "tts" {
                return value;
            }
        }
    }
}

#[tokio::test]
async fn client_direct_speech_skips_llm_and_dialogue_history_and_llm_frames_stay_unchanged() {
    let llm_requests = Arc::new(Mutex::new(Vec::new()));
    let providers = Arc::new(ProviderSet::with_all(
        Arc::new(FakeVad),
        Arc::new(FakeAsr),
        Arc::new(RecordingLlm(Arc::clone(&llm_requests))),
        Arc::new(FakeTts),
    ));
    let (base, task) = start_router_with(providers).await;
    let mut socket = connect_router_features(&base, true).await;
    socket
        .send(Message::Text(
            serde_json::json!({
                "type":"direct_speech", "request_id":"no-llm", "text":"Den gio uong thuoc"
            })
            .to_string()
            .into(),
        ))
        .await
        .unwrap();
    loop {
        let value = next_tts_json(&mut socket).await;
        assert_eq!(value["request_id"], "no-llm", "unexpected frame: {value}");
        if value["state"] == "result" {
            assert_eq!(value["outcome"], "completed");
            break;
        }
    }
    assert!(
        llm_requests.lock().unwrap().is_empty(),
        "direct speech reached the LLM"
    );

    // An ordinary LLM turn on a `direct_tts` session keeps its frames free of direct metadata,
    // and the model never sees the direct text in its history.
    socket
        .send(Message::Text(
            r#"{"type":"listen","state":"start","mode":"auto"}"#.into(),
        ))
        .await
        .unwrap();
    socket
        .send(Message::Text(
            r#"{"type":"listen","state":"detect","text":"xin chao"}"#.into(),
        ))
        .await
        .unwrap();
    loop {
        let value = next_tts_json(&mut socket).await;
        assert!(
            value.get("source").is_none(),
            "LLM frame gained metadata: {value}"
        );
        assert!(
            value.get("request_id").is_none(),
            "LLM frame gained metadata: {value}"
        );
        if value["state"] == "stop" {
            break;
        }
    }
    let requests = llm_requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].contains("xin chao"));
    assert!(
        !requests[0].contains("uong thuoc"),
        "direct speech entered Dialogue History: {}",
        requests[0]
    );
    socket.close(None).await.unwrap();
    task.abort();
}

#[tokio::test]
async fn client_direct_speech_abort_ends_with_cancelled_result() {
    let providers = Arc::new(ProviderSet::with_all(
        Arc::new(FakeVad),
        Arc::new(FakeAsr),
        Arc::new(FailingLlm),
        Arc::new(LongTts),
    ));
    let (base, task) = start_router_with(providers).await;
    let mut socket = connect_router_features(&base, true).await;
    socket
        .send(Message::Text(
            serde_json::json!({
                "type":"direct_speech", "request_id":"abort-me", "text":"long reminder"
            })
            .to_string()
            .into(),
        ))
        .await
        .unwrap();
    loop {
        let frame = timeout(Duration::from_secs(2), socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        if let Message::Text(text) = frame {
            let value: serde_json::Value = serde_json::from_str(&text).unwrap();
            if value["state"] == "start" {
                assert_eq!(value["request_id"], "abort-me");
                assert_eq!(value["source"], "client_direct");
                break;
            }
        }
    }
    socket
        .send(Message::Text(
            serde_json::json!({"type":"abort"}).to_string().into(),
        ))
        .await
        .unwrap();
    loop {
        let frame = timeout(Duration::from_secs(2), socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        if let Message::Text(text) = frame {
            let value: serde_json::Value = serde_json::from_str(&text).unwrap();
            if value["type"] == "tts" && value["state"] == "result" {
                assert_eq!(value["request_id"], "abort-me");
                assert_eq!(value["source"], "client_direct");
                assert_eq!(value["outcome"], "cancelled");
                break;
            }
        }
    }
    socket.close(None).await.unwrap();
    task.abort();
}

#[tokio::test]
async fn admin_direct_speech_uses_current_session_and_rejects_offline_legacy_and_overrides() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let asr_calls = Arc::new(AtomicUsize::new(0));
    let providers = Arc::new(ProviderSet::with_all(
        Arc::new(FakeVad),
        Arc::new(CountedAsr(Arc::clone(&asr_calls))),
        Arc::new(FailingLlm),
        Arc::new(RecordingTts(Arc::clone(&requests))),
    ));
    let (base, task) = start_router_with(providers).await;
    let admin = crate::support::admin_auth::admin_web_token(&reqwest::Client::new(), &base).await;
    let http = reqwest::Client::new();
    let path = format!("{base}/api/admin/devices/tracer-device/speak");
    let body = serde_json::json!({"request_id":"admin-1","text":"An admin notification: {\"voltage\":5}."});
    assert_eq!(
        http.post(&path).json(&body).send().await.unwrap().status(),
        reqwest::StatusCode::UNAUTHORIZED
    );
    let response = http
        .post(&path)
        .bearer_auth(&admin)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        response.json::<serde_json::Value>().await.unwrap()["error"]["code"],
        "device_offline"
    );
    let mut legacy = connect_router(&base).await;
    legacy
        .send(Message::Text(
            serde_json::json!({
                "type":"direct_speech", "request_id":"legacy-1", "text":"hello"
            })
            .to_string()
            .into(),
        ))
        .await
        .unwrap();
    let legacy_rejection = timeout(Duration::from_secs(2), legacy.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let Message::Text(legacy_rejection) = legacy_rejection else {
        panic!("expected unsupported-feature result")
    };
    let legacy_rejection: serde_json::Value = serde_json::from_str(&legacy_rejection).unwrap();
    assert_eq!(legacy_rejection["request_id"], "legacy-1");
    assert_eq!(legacy_rejection["source"], "client_direct");
    assert_eq!(legacy_rejection["outcome"], "rejected");
    assert_eq!(legacy_rejection["reason"], "unsupported_feature");
    assert_eq!(
        http.post(&path)
            .bearer_auth(&admin)
            .json(&body)
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::CONFLICT
    );
    let mut socket = connect_router_features(&base, true).await;
    let _ = timeout(Duration::from_secs(2), legacy.next()).await;
    let presence: serde_json::Value = http
        .get(format!("{base}/api/admin/devices/tracer-device"))
        .bearer_auth(&admin)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(presence["ws_online"], true);
    assert_eq!(presence["direct_tts_supported"], true);
    let spoof = serde_json::json!({"request_id":"spoof","text":"hello","provider_id":"evil"});
    assert_eq!(
        http.post(&path)
            .bearer_auth(&admin)
            .json(&spoof)
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::BAD_REQUEST
    );
    let invalid = serde_json::json!({"request_id":"bad","text":"\u{0001}"});
    assert_eq!(
        http.post(&path)
            .bearer_auth(&admin)
            .json(&invalid)
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::BAD_REQUEST
    );
    let response = http
        .post(&path)
        .bearer_auth(&admin)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::ACCEPTED);
    assert_eq!(
        response.json::<serde_json::Value>().await.unwrap()["status"],
        "accepted"
    );
    socket
        .send(Message::Text(
            serde_json::json!({
                "type":"direct_speech", "request_id":"client-during-admin",
                "text":"client request"
            })
            .to_string()
            .into(),
        ))
        .await
        .unwrap();
    let mut observed = Vec::new();
    let mut audio = 0;
    let mut saw_shared_rate_rejection = false;
    loop {
        let frame = timeout(Duration::from_secs(2), socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        match frame {
            Message::Text(text) => {
                let value: serde_json::Value = serde_json::from_str(&text).unwrap();
                assert_eq!(
                    value["type"], "tts",
                    "Direct Speech invoked ASR/LLM: {value}"
                );
                let state = value["state"].as_str().unwrap();
                if value["request_id"] == "client-during-admin" {
                    assert_eq!(value["source"], "client_direct");
                    assert_eq!(value["outcome"], "rejected");
                    assert_eq!(value["reason"], "rate_limited");
                    saw_shared_rate_rejection = true;
                    if observed.contains(&"result".to_owned()) {
                        break;
                    }
                    continue;
                }
                if state == "start" || state == "stop" {
                    assert_eq!(value["source"], "admin_direct");
                    assert_eq!(value["request_id"], "admin-1");
                }
                if state == "sentence_start" {
                    assert!(value.get("source").is_none());
                    assert!(value.get("request_id").is_none());
                }
                observed.push(state.to_owned());
                if state == "result" {
                    assert_eq!(value["outcome"], "completed");
                    if saw_shared_rate_rejection {
                        break;
                    }
                }
            }
            Message::Binary(packet) => {
                assert_eq!(observed, ["start", "sentence_start"]);
                let mut decoder = Decoder::new(24_000, Channels::Mono).unwrap();
                assert_eq!(
                    decoder.decode(&packet, &mut [0_i16; 1_440], false).unwrap(),
                    1_440
                );
                audio += 1;
            }
            other => panic!("unexpected frame {other:?}"),
        }
    }
    assert_eq!(observed, ["start", "sentence_start", "stop", "result"]);
    assert!(saw_shared_rate_rejection);
    assert_eq!(audio, 1);
    assert_eq!(
        *requests.lock().unwrap(),
        ["An admin notification: {\"voltage\":5}."]
    );
    assert_eq!(asr_calls.load(Ordering::SeqCst), 0);
    assert_eq!(
        http.post(&path)
            .bearer_auth(&admin)
            .json(&body)
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::TOO_MANY_REQUESTS
    );
    tokio::time::sleep(Duration::from_secs(1)).await;
    socket
        .send(Message::Text(
            serde_json::json!({
                "type":"direct_speech", "request_id":"client-1", "text":"Đến giờ uống thuốc"
            })
            .to_string()
            .into(),
        ))
        .await
        .unwrap();
    let mut client_states = Vec::new();
    loop {
        let frame = timeout(Duration::from_secs(2), socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        if let Message::Text(text) = frame {
            let value: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert_eq!(value["type"], "tts", "unexpected frame: {value}");
            assert_eq!(
                value["request_id"], "client-1",
                "unexpected TTS frame: {value}"
            );
            assert_eq!(value["source"], "client_direct");
            client_states.push(value["state"].as_str().unwrap().to_owned());
            if value["state"] == "result" {
                assert_eq!(value["outcome"], "completed");
                break;
            }
        }
    }
    assert_eq!(client_states, ["start", "sentence_start", "stop", "result"]);
    assert_eq!(asr_calls.load(Ordering::SeqCst), 0);
    socket
        .send(Message::Text(
            serde_json::json!({
                "type":"direct_speech", "request_id":"client-too-soon", "text":"try again"
            })
            .to_string()
            .into(),
        ))
        .await
        .unwrap();
    let Message::Text(rate_limited) = timeout(Duration::from_secs(2), socket.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
    else {
        panic!("expected rate-limited result")
    };
    let rate_limited: serde_json::Value = serde_json::from_str(&rate_limited).unwrap();
    assert_eq!(rate_limited["request_id"], "client-too-soon");
    assert_eq!(rate_limited["source"], "client_direct");
    assert_eq!(rate_limited["outcome"], "rejected");
    assert_eq!(rate_limited["reason"], "rate_limited");
    socket
        .send(Message::Text(
            serde_json::json!({
                "type":"direct_speech", "request_id":"too-long", "text":"a".repeat(1_025)
            })
            .to_string()
            .into(),
        ))
        .await
        .unwrap();
    let too_long = next_tts_json(&mut socket).await;
    assert_eq!(too_long["request_id"], "too-long");
    assert_eq!(
        too_long["reason"], "invalid_text",
        "invalid text inside the cooldown must report invalid_text, not rate_limited"
    );
    tokio::time::sleep(Duration::from_secs(1)).await;
    socket
        .send(Message::Text(
            serde_json::json!({
                "type":"direct_speech", "request_id":"empty-text", "text":""
            })
            .to_string()
            .into(),
        ))
        .await
        .unwrap();
    let Message::Text(invalid_text) = timeout(Duration::from_secs(2), socket.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
    else {
        panic!("expected invalid-text result")
    };
    let invalid_text: serde_json::Value = serde_json::from_str(&invalid_text).unwrap();
    assert_eq!(invalid_text["request_id"], "empty-text");
    assert_eq!(invalid_text["source"], "client_direct");
    assert_eq!(invalid_text["reason"], "invalid_text");
    socket
        .send(Message::Text(
            serde_json::json!({
                "type":"direct_speech", "request_id":"not valid", "text":"hello"
            })
            .to_string()
            .into(),
        ))
        .await
        .unwrap();
    let Message::Text(invalid_request_id) = timeout(Duration::from_secs(2), socket.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
    else {
        panic!("expected invalid-request-id result")
    };
    let invalid_request_id: serde_json::Value = serde_json::from_str(&invalid_request_id).unwrap();
    assert_eq!(invalid_request_id["request_id"], "not valid");
    assert_eq!(invalid_request_id["reason"], "invalid_request_id");
    socket
        .send(Message::Text(
            serde_json::json!({"type":"listen","state":"start","mode":"manual"})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    for _ in 0..40 {
        if asr_calls.load(Ordering::SeqCst) > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(
        asr_calls.load(Ordering::SeqCst),
        1,
        "manual capture must open before admission is probed"
    );
    socket
        .send(Message::Text(
            serde_json::json!({
                "type":"direct_speech", "request_id":"while-listening", "text":"hello"
            })
            .to_string()
            .into(),
        ))
        .await
        .unwrap();
    let Message::Text(busy_direct_speech) = timeout(Duration::from_secs(2), socket.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
    else {
        panic!("expected busy result")
    };
    let busy_direct_speech: serde_json::Value = serde_json::from_str(&busy_direct_speech).unwrap();
    assert_eq!(busy_direct_speech["request_id"], "while-listening");
    assert_eq!(busy_direct_speech["source"], "client_direct");
    assert_eq!(busy_direct_speech["reason"], "session_busy");
    let busy = http
        .post(&path)
        .bearer_auth(&admin)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(busy.status(), reqwest::StatusCode::CONFLICT);
    assert_eq!(
        busy.json::<serde_json::Value>().await.unwrap()["error"]["code"],
        "session_busy"
    );
    socket.close(None).await.unwrap();
    for _ in 0..40 {
        let presence: serde_json::Value = http
            .get(format!("{base}/api/admin/devices/tracer-device"))
            .bearer_auth(&admin)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if presence["ws_online"] == false {
            task.abort();
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("closed session retained live presence");
}
