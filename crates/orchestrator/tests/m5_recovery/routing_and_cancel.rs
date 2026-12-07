use super::*;

#[tokio::test]
async fn restoring_the_original_routing_identity_unblocks_recovery() {
    let env = Env::new();
    let sid = stale_with_fingerprint_of(&env, "http://127.0.0.1:9/v1").await;
    let changed = ScriptedGateway::new();
    let o = build(
        env.config_with(env.agents(&[]), "http://127.0.0.1:10/v1", "key-1"),
        &changed,
        vec![],
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(
        o.sessions()
            .result(&alice(), &sid, "turn-1")
            .await
            .unwrap()
            .error
            .unwrap()
            .code,
        "PROVIDER_CONFIG_CHANGED"
    );
    o.shutdown().await.unwrap();

    let gw = ScriptedGateway::new();
    gw.push_text("back on the original endpoint");
    let o = build(
        env.config_with(env.agents(&[]), "http://127.0.0.1:9/v1", "key-1"),
        &gw,
        vec![],
    )
    .await
    .unwrap();
    let r = wait_terminal(&o, &sid, "turn-1").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(r.attempt, 1);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn credential_rotation_alone_does_not_block_recovery() {
    let env = Env::new();
    let sid = stale_with_fingerprint_of(&env, "http://127.0.0.1:9/v1").await;
    let gw = ScriptedGateway::new();
    gw.push_text("rotated and resumed");
    let o = build(
        env.config_with(
            env.agents(&[]),
            "http://127.0.0.1:9/v1",
            "a-completely-new-key",
        ),
        &gw,
        vec![],
    )
    .await
    .unwrap();
    let r = wait_terminal(&o, &sid, "turn-1").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(r.attempt, 1);
    // Fingerprint không đổi vì key không thuộc routing identity.
    let mut c = env.sql().await;
    let fps = sqlx::query(
        "SELECT DISTINCT provider_config_fingerprint FROM agent_runs WHERE session_id = ?1",
    )
    .bind(&sid)
    .fetch_all(&mut c)
    .await
    .unwrap();
    assert_eq!(fps.len(), 1);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn changed_model_for_the_same_alias_also_blocks_recovery() {
    let env = Env::new();
    let sid = stale_with_fingerprint_of(&env, "http://127.0.0.1:9/v1").await;
    let gw = ScriptedGateway::new();
    let agents = vec![env.root("a-different-model", &[]), env.reviewer(&[])];
    let o = build(env.config(agents), &gw, vec![]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let r = o.sessions().result(&alice(), &sid, "turn-1").await.unwrap();
    assert_eq!(r.status, RunStatus::Interrupted);
    assert_eq!(r.error.unwrap().code, "PROVIDER_CONFIG_CHANGED");
    assert_eq!(gw.call_count(), 0);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn at42_resumed_attempt_never_borrows_the_prior_attempts_assistant_text() {
    let env = Env::new();
    let (ro, _) = Probe::new("ro", ToolEffect::ReadOnly, Behavior::Echo);
    let (sid, fp) = fresh_session(&env, vec![ro.clone()], &["ro"]).await;
    {
        let mut c = env.sql().await;
        let mut s = Seed::new(&mut c, &sid);
        s.user("question").await;
        s.run("r0", "turn-1", 0, &fp, "running", None).await;
        // Attempt cũ đã có assistant message (kèm text) trước khi chết.
        s.message(
            Some("r0"),
            "assistant",
            json!({ "text": "STALE TEXT FROM THE PRIOR ATTEMPT" }),
            None,
            None,
        )
        .await;
        s.finish().await;
    }
    let gw = ScriptedGateway::new();
    gw.hold();
    gw.push_text("fresh final");
    let o = build(env.config(env.agents(&["ro"])), &gw, vec![ro])
        .await
        .unwrap();
    wait_until(|| gw.call_count() == 1).await;
    let r = o.sessions().result(&alice(), &sid, "turn-1").await.unwrap();
    assert_eq!(r.status, RunStatus::Running);
    assert_eq!(r.attempt, 1);
    assert_eq!(r.output, None, "attempt in flight has no output");
    assert_eq!(r.final_message_id, None);
    gw.release();
    let r = wait_terminal(&o, &sid, "turn-1").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(r.output.as_deref(), Some("fresh final"));
    let mut c = env.sql().await;
    let owner_run = one(
        &mut c,
        "SELECT run_id FROM messages WHERE id = ?1",
        r.final_message_id.as_ref().unwrap(),
    )
    .await;
    assert_eq!(
        owner_run, r.run_id,
        "final pointer belongs to the terminal attempt"
    );
    assert_ne!(owner_run, "r0");
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn cancel_stops_the_active_run_as_cancelled_and_keeps_the_session_usable() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let o = build(env.config(env.agents(&[])), &gw, vec![])
        .await
        .unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    gw.hold();
    let t = o.sessions().submit(&alice(), &sid, "slow").await.unwrap();
    wait_until(|| gw.call_count() == 1).await;

    // Người khác không hủy được; idle session thì cancel là no-op.
    let intruder = CallerContext::new("mallory", "ws1");
    assert_eq!(
        o.sessions()
            .cancel(&intruder, &sid)
            .await
            .unwrap_err()
            .code(),
        ErrorCode::PermissionDenied
    );
    o.sessions().cancel(&alice(), &sid).await.unwrap();
    let r = wait_terminal(&o, &sid, &t.turn_id).await;
    assert_eq!(r.status, RunStatus::Cancelled);
    assert_eq!(r.error.unwrap().code, "CANCELLED");
    assert_eq!(r.output, None);
    o.sessions().cancel(&alice(), &sid).await.unwrap(); // idempotent

    gw.release();
    gw.push_text("after cancel");
    let t2 = o.sessions().submit(&alice(), &sid, "again").await.unwrap();
    assert_eq!(
        wait_terminal(&o, &sid, &t2.turn_id).await.status,
        RunStatus::Completed
    );
    // Cancel là terminal: restart không tự resume nó.
    o.shutdown().await.unwrap();
    let gw2 = ScriptedGateway::new();
    let o2 = build(env.config(env.agents(&[])), &gw2, vec![])
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(
        o2.sessions()
            .result(&alice(), &sid, &t.turn_id)
            .await
            .unwrap()
            .status,
        RunStatus::Cancelled
    );
    assert_eq!(gw2.call_count(), 0);
    o2.shutdown().await.unwrap();
}

#[tokio::test]
async fn cancel_of_a_parent_propagates_to_the_active_child_without_fake_results() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("c1", "subagent", sub_new("long job"))]);
    // Request của child bị chặn ở gateway (tới khi bị hủy).
    gw.push_delayed(
        Duration::from_secs(120),
        ModelResponse {
            text: "never".into(),
            finish_reason: "end_turn".into(),
            tool_calls: Vec::new(),
            usage: None,
        },
    );
    let o = build(env.config(env.agents(&["subagent"])), &gw, vec![])
        .await
        .unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let t = o
        .sessions()
        .submit(&alice(), &sid, "delegate")
        .await
        .unwrap();
    wait_until(|| gw.call_count() == 2).await;

    o.sessions().cancel(&alice(), &sid).await.unwrap();
    let r = wait_terminal(&o, &sid, &t.turn_id).await;
    assert_eq!(r.status, RunStatus::Cancelled);

    let mut c = env.sql().await;
    let child = sqlx::query(
        "SELECT r.status, r.error_code FROM agent_runs r JOIN sessions s ON s.id = r.session_id \
         WHERE s.parent_session_id = ?1",
    )
    .bind(&sid)
    .fetch_one(&mut c)
    .await
    .unwrap();
    // Child cũng được hủy (đợi nó ghi terminal).
    let mut child_status: String = child.get(0);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while child_status == "running" {
        assert!(
            tokio::time::Instant::now() < deadline,
            "child still running"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
        child_status = sqlx::query(
            "SELECT r.status FROM agent_runs r JOIN sessions s ON s.id = r.session_id \
             WHERE s.parent_session_id = ?1",
        )
        .bind(&sid)
        .fetch_one(&mut c)
        .await
        .unwrap()
        .get(0);
    }
    assert_eq!(child_status, "cancelled");
    let inv =
        sqlx::query("SELECT status, child_session_id FROM tool_invocations WHERE session_id = ?1")
            .bind(&sid)
            .fetch_one(&mut c)
            .await
            .unwrap();
    assert_eq!(inv.get::<String, _>(0), "cancelled");
    assert!(inv.get::<Option<String>, _>(1).is_some(), "child link kept");
    assert!(tool_texts(&history(&o, &sid).await).is_empty());
    assert_eq!(gw.call_count(), 2, "no further model request after cancel");
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn cancelling_only_the_child_returns_a_technical_result_to_the_parent() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("c1", "subagent", sub_new("job"))]);
    gw.push_delayed(
        Duration::from_secs(120),
        ModelResponse {
            text: "never".into(),
            finish_reason: "end_turn".into(),
            tool_calls: Vec::new(),
            usage: None,
        },
    );
    gw.push_text("parent saw the child cancelled");
    let o = build(env.config(env.agents(&["subagent"])), &gw, vec![])
        .await
        .unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let t = o
        .sessions()
        .submit(&alice(), &sid, "delegate")
        .await
        .unwrap();
    wait_until(|| gw.call_count() == 2).await;
    let mut c = env.sql().await;
    let child_sid: String = sqlx::query("SELECT id FROM sessions WHERE parent_session_id = ?1")
        .bind(&sid)
        .fetch_one(&mut c)
        .await
        .unwrap()
        .get(0);
    o.sessions().cancel(&alice(), &child_sid).await.unwrap();
    let r = wait_terminal(&o, &sid, &t.turn_id).await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    let texts = tool_texts(&history(&o, &sid).await);
    assert!(
        texts[0].contains("stop_reason=\"CANCELLED\"") && texts[0].contains("retryable=\"false\""),
        "{texts:?}"
    );
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn cancel_lets_a_cooperative_mutating_tool_stop_and_never_replays_it() {
    let env = Env::new();
    let (mt, runs) = Probe::new("mt", ToolEffect::Mutating, Behavior::UntilCancelled);
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("c1", "mt", json!({"text": "a"}))]);
    gw.push_text("never");
    let o = build(env.config(env.agents(&["mt"])), &gw, vec![mt])
        .await
        .unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let t = o.sessions().submit(&alice(), &sid, "go").await.unwrap();
    wait_until(|| runs.load(Ordering::SeqCst) == 1).await;
    o.sessions().cancel(&alice(), &sid).await.unwrap();
    let r = wait_terminal(&o, &sid, &t.turn_id).await;
    assert_eq!(r.status, RunStatus::Cancelled);
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    assert_eq!(gw.call_count(), 1, "no LLM step after cancel");
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn submit_after_shutdown_is_rejected_before_any_commit() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let o = build(env.config(env.agents(&[])), &gw, vec![])
        .await
        .unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    o.shutdown().await.unwrap();

    for err in [
        o.sessions()
            .submit(&alice(), &sid, "late")
            .await
            .unwrap_err(),
        o.sessions().create(&alice(), "root").await.unwrap_err(),
        o.sessions().cancel(&alice(), &sid).await.unwrap_err(),
    ] {
        assert_eq!(err.code(), ErrorCode::ShuttingDown);
    }
    let mut c = env.sql().await;
    assert_eq!(
        count(
            &mut c,
            "SELECT COUNT(*) FROM messages WHERE session_id = ?1",
            &sid
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &mut c,
            "SELECT COUNT(*) FROM agent_runs WHERE session_id = ?1",
            &sid
        )
        .await,
        0
    );
    assert_eq!(
        count(&mut c, "SELECT COUNT(*) FROM sessions WHERE ?1 = ?1", &sid).await,
        1
    );
    assert_eq!(gw.call_count(), 0);
}
