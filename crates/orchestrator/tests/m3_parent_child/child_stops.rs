use super::support::*;

#[tokio::test]
async fn child_exhausted_structured() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (probe, _) = Probe::new("probe", ToolEffect::ReadOnly, Behavior::Echo);

    // Root gọi subagent
    gw.push_tool_calls("", vec![("c1", "subagent", sub_new("reviewer", "collect"))]);
    // Child step 1 gọi tool probe thành công (tạo partial output trong turn của child)
    gw.push_tool_calls("", vec![("p1", "probe", json!({"text": "partial-chunk"}))]);
    // Child step 2 (attempt 0) gặp lỗi tạm thời -> waiting_retry
    gw.push_error(GatewayError::Timeout);
    // Attempt 0 đã có step nên chưa tính vào giới hạn; attempt 1 và 2 không có tiến độ ->
    // vượt max_resume_attempts = 1 -> RECOVERY_ATTEMPTS_EXHAUSTED
    gw.push_error(GatewayError::Timeout);
    gw.push_error(GatewayError::Timeout);
    // Root nhận structured subagent failure và kết thúc
    gw.push_text("root handled exhausted child");

    let mut cfg = env.config(vec![
        env.root(&["subagent"], &[]),
        env.reviewer(&["probe"], &[]),
    ]);
    cfg.runtime.max_resume_attempts = 1;
    cfg.set_fast_retries(0);
    let o = build(cfg, &gw, vec![probe]).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();

    tokio::time::pause();
    let turn = o.sessions().submit(&alice(), &sid, "go").await.unwrap();
    let started = std::time::Instant::now();
    let r = loop {
        let res = o
            .sessions()
            .result(&alice(), &sid, &turn.turn_id)
            .await
            .unwrap();
        if res.status.is_terminal() {
            break res;
        }
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "run stuck: {res:?}"
        );
        tokio::time::sleep(Duration::from_secs(1)).await;
    };

    assert_eq!(r.status, RunStatus::Completed, "{r:?}");
    let tool_msg = &tool_texts(&history(&o, &sid).await)[0];
    assert!(tool_msg.contains("state=\"failed\""), "{tool_msg}");
    assert!(tool_msg.contains("retryable=\"true\""), "{tool_msg}");
    assert!(
        tool_msg.contains("stop_reason=\"RECOVERY_ATTEMPTS_EXHAUSTED\""),
        "{tool_msg}"
    );
    assert!(tool_msg.contains("probe:partial-chunk"), "{tool_msg}");

    let mut c = env.sql().await;
    let row = sqlx::query(
        "SELECT child_session_id, child_turn_id, result_json FROM tool_invocations \
         WHERE session_id = ?1 AND tool_name = 'subagent'",
    )
    .bind(&sid)
    .fetch_one(&mut c)
    .await
    .unwrap();
    let child_sid: String = row.get("child_session_id");
    let child_turn: String = row.get("child_turn_id");
    let result_json: String = row.get("result_json");
    let parsed: Value = serde_json::from_str(&result_json).unwrap();
    assert_eq!(parsed["session_id"], json!(child_sid));
    assert_eq!(parsed["status"], json!("failed"));
    assert_eq!(parsed["stop_reason"], json!("RECOVERY_ATTEMPTS_EXHAUSTED"));
    assert_eq!(parsed["retryable"], json!(true));
    assert_eq!(parsed["partial_result"], json!("probe:partial-chunk"));

    let child_res = o
        .sessions()
        .result(&alice(), &child_sid, &child_turn)
        .await
        .unwrap();
    assert_eq!(child_res.status, RunStatus::Failed);
    assert_eq!(
        child_res.partial_output.as_deref(),
        Some("probe:partial-chunk")
    );
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn cancel_tree_while_child_renders() {
    let env = Env::new();
    let (slow_render, runs) = Probe::new(
        "probe",
        ToolEffect::Mutating,
        Behavior::Sleep(Duration::from_secs(600)),
    );
    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "",
        vec![("s1", "subagent", sub_new("reviewer", "render clip"))],
    );
    gw.push_tool_calls("", vec![("p1", "probe", json!({"text": "render"}))]);

    let mut cfg = env.config(vec![
        env.root(&["subagent"], &[]),
        env.reviewer(&["probe"], &[]),
    ]);
    cfg.runtime.tool_timeout = Duration::from_secs(1200);
    let o = build(cfg, &gw, vec![slow_render]).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let turn = o.sessions().submit(&alice(), &sid, "go").await.unwrap();
    while runs.load(Ordering::SeqCst) == 0 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    tokio::time::pause();
    o.sessions().cancel(&alice(), &sid).await.unwrap();

    let started = std::time::Instant::now();
    let r = loop {
        let res = o
            .sessions()
            .result(&alice(), &sid, &turn.turn_id)
            .await
            .unwrap();
        if res.status.is_terminal() {
            break res;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "cancel_tree_while_child_renders parent stuck: {res:?}"
        );
        tokio::time::sleep(Duration::from_secs(1)).await;
    };
    assert_eq!(r.status, RunStatus::Cancelled, "{r:?}");

    let mut c = env.sql().await;
    let row = sqlx::query(
        "SELECT child_session_id, child_turn_id FROM tool_invocations \
         WHERE session_id = ?1 AND tool_name = 'subagent'",
    )
    .bind(&sid)
    .fetch_one(&mut c)
    .await
    .unwrap();
    let child_sid: String = row.get("child_session_id");
    let child_turn: String = row.get("child_turn_id");

    let child_res = loop {
        let res = o
            .sessions()
            .result(&alice(), &child_sid, &child_turn)
            .await
            .unwrap();
        if res.status.is_terminal() {
            break res;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "cancel_tree_while_child_renders child stuck: {res:?}"
        );
        tokio::time::sleep(Duration::from_secs(1)).await;
    };
    assert_eq!(child_res.status, RunStatus::Cancelled, "{child_res:?}");
    o.shutdown().await.unwrap();
}

/// Child chạm step cap vẫn trả text, nhưng cha phải thấy rõ việc chưa xong để giao tiếp phần còn lại.
#[tokio::test]
async fn parent_sees_when_a_child_stopped_at_its_step_limit() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (probe, _) = Probe::new("probe", ToolEffect::ReadOnly, Behavior::Echo);
    gw.push_tool_calls(
        "",
        vec![("s1", "subagent", sub_new("reviewer", "process all videos"))],
    );
    gw.push_tool_calls("", vec![("p1", "probe", json!({"text": "video-1"}))]);
    gw.push_text("done video-1; remaining: video-2");
    gw.push_text("root noticed the remaining work");

    let cfg = env.config(vec![
        env.root(&["subagent"], &[]),
        env.reviewer(&["probe"], &[]).with_steps(1),
    ]);
    let o = build(cfg, &gw, vec![probe]).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let turn = o.sessions().submit(&alice(), &sid, "go").await.unwrap();
    let r = wait_terminal(&o, &alice(), &sid, &turn.turn_id).await;
    assert_eq!(r.status, RunStatus::Completed);

    let to_root = gw.agent_requests().last().unwrap().clone();
    let delegated = to_root
        .messages
        .iter()
        .find(|m| m.text.contains("done video-1"))
        .expect("child result reaches the parent");
    assert!(
        delegated
            .text
            .contains("stop_reason=\"STEP_LIMIT_REACHED\""),
        "{}",
        delegated.text
    );
    assert!(
        delegated.text.contains("incomplete=\"true\""),
        "{}",
        delegated.text
    );
}
