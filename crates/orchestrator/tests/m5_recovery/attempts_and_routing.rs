use super::*;

#[tokio::test]
async fn at49_resolution_is_validated_and_rejected_requests_change_nothing() {
    let (env, sid, gw, o, _) = blocked_env().await;
    let completed =
        |call_id: &str, content: &str, evidence: &str| VerifiedToolResolution::ConfirmedCompleted {
            outcome: ToolOutcome {
                call_id: call_id.into(),
                content: content.into(),
                metadata: Value::Null,
            },
            evidence: evidence.into(),
        };
    let messages_before = {
        let mut c = env.sql().await;
        count(
            &mut c,
            "SELECT COUNT(*) FROM messages WHERE session_id = ?1",
            &sid,
        )
        .await
    };
    let denied = |e: OrchestratorError, code: ErrorCode| {
        assert_eq!(e.code(), code, "{e}");
    };

    // Không có capability của operator.
    let plain = OperatorContext::new("op-1", "alice", "ws1");
    denied(
        o.resolve_interrupted_invocation(&plain, &sid, "inv-mt", completed("c1", "r", "e"))
            .await
            .unwrap_err(),
        ErrorCode::PermissionDenied,
    );
    // Sai owner / workspace.
    for other in [
        OperatorContext::new("op-1", "mallory", "ws1").with_resolve_capability(),
        OperatorContext::new("op-1", "alice", "ws2").with_resolve_capability(),
    ] {
        denied(
            o.resolve_interrupted_invocation(&other, &sid, "inv-mt", completed("c1", "r", "e"))
                .await
                .unwrap_err(),
            ErrorCode::PermissionDenied,
        );
    }
    // Chỉ nhận internal invocation ID: provider call ID / ID lạ → NOT_FOUND.
    for bad in ["c1", "no-such-invocation"] {
        denied(
            o.resolve_interrupted_invocation(&operator(), &sid, bad, completed("c1", "r", "e"))
                .await
                .unwrap_err(),
            ErrorCode::NotFound,
        );
    }
    // Invocation của session khác không resolve được qua session này.
    denied(
        o.resolve_interrupted_invocation(
            &operator(),
            "other-session",
            "inv-mt",
            completed("c1", "r", "e"),
        )
        .await
        .unwrap_err(),
        ErrorCode::NotFound,
    );
    // Outcome không thuộc invocation, evidence rỗng/điều khiển, outcome quá cỡ.
    denied(
        o.resolve_interrupted_invocation(&operator(), &sid, "inv-mt", completed("c2", "r", "e"))
            .await
            .unwrap_err(),
        ErrorCode::InvalidInput,
    );
    for evidence in ["", "   ", "bad\u{7}evidence"] {
        denied(
            o.resolve_interrupted_invocation(
                &operator(),
                &sid,
                "inv-mt",
                completed("c1", "r", evidence),
            )
            .await
            .unwrap_err(),
            ErrorCode::InvalidInput,
        );
    }
    denied(
        o.resolve_interrupted_invocation(
            &operator(),
            &sid,
            "inv-mt",
            completed("c1", &"x".repeat(9 * 1024 * 1024), "e"),
        )
        .await
        .unwrap_err(),
        ErrorCode::InvalidInput,
    );
    // Invocation chưa `interrupted` (requested) không phải đối tượng reconcile.
    denied(
        o.resolve_interrupted_invocation(&operator(), &sid, "inv-ro", completed("c2", "r", "e"))
            .await
            .unwrap_err(),
        ErrorCode::InvalidInput,
    );

    // Không có gì bị ghi, run vẫn bị chặn, model chưa được gọi.
    let mut c = env.sql().await;
    assert_eq!(
        count(
            &mut c,
            "SELECT COUNT(*) FROM messages WHERE session_id = ?1",
            &sid
        )
        .await,
        messages_before
    );
    assert_eq!(
        one(
            &mut c,
            "SELECT status FROM tool_invocations WHERE id = ?1",
            "inv-mt"
        )
        .await,
        "interrupted"
    );
    assert_eq!(
        o.sessions()
            .result(&alice(), &sid, "turn-1")
            .await
            .unwrap()
            .status,
        RunStatus::Interrupted
    );
    assert_eq!(gw.call_count(), 0);

    // Hợp lệ → resolve; resolve lần hai bị từ chối (không còn chờ).
    gw.push_text("ok");
    o.resolve_interrupted_invocation(
        &operator(),
        &sid,
        "inv-mt",
        completed("c1", "receipt", "seen"),
    )
    .await
    .unwrap();
    denied(
        o.resolve_interrupted_invocation(
            &operator(),
            &sid,
            "inv-mt",
            completed("c1", "again", "seen"),
        )
        .await
        .unwrap_err(),
        ErrorCode::InvalidInput,
    );
    wait_terminal(&o, &sid, "turn-1").await;
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn at49_resume_waits_until_every_unknown_mutation_is_resolved() {
    let env = Env::new();
    let (mt, mt_runs) = Probe::new("mt", ToolEffect::Mutating, Behavior::Echo);
    let (sid, fp) = fresh_session(&env, vec![mt.clone()], &["mt"]).await;
    {
        let mut c = env.sql().await;
        let mut s = Seed::new(&mut c, &sid);
        s.user("two writes").await;
        s.run("r0", "turn-1", 0, &fp, "running", None).await;
        let a = s.assistant_calls("r0", &[("c1", "mt"), ("c2", "mt")]).await;
        s.invocation("r0", &a, "inv1", "c1", "mt", "running").await;
        s.invocation("r0", &a, "inv2", "c2", "mt", "interrupted")
            .await;
        s.finish().await;
    }
    let gw = ScriptedGateway::new();
    gw.push_text("both resolved");
    let o = build(env.config(env.agents(&["mt"])), &gw, vec![mt])
        .await
        .unwrap();
    let resolve = |inv: &'static str, call: &'static str| {
        let o = &o;
        let sid = sid.clone();
        async move {
            o.resolve_interrupted_invocation(
                &operator(),
                &sid,
                inv,
                VerifiedToolResolution::ConfirmedCompleted {
                    outcome: ToolOutcome {
                        call_id: call.into(),
                        content: format!("{inv}-done"),
                        metadata: Value::Null,
                    },
                    evidence: "checked".into(),
                },
            )
            .await
            .unwrap();
        }
    };
    resolve("inv1", "c1").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let r = o.sessions().result(&alice(), &sid, "turn-1").await.unwrap();
    assert_eq!(r.status, RunStatus::Interrupted, "still blocked by inv2");
    assert_eq!(r.attempt, 0);
    assert_eq!(gw.call_count(), 0);

    resolve("inv2", "c2").await;
    let r = wait_terminal(&o, &sid, "turn-1").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(mt_runs.load(Ordering::SeqCst), 0);
    assert_eq!(
        tool_texts(&history(&o, &sid).await),
        ["inv1-done", "inv2-done"]
    );
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn recovery_attempts_are_bounded_and_exhaustion_needs_attention() {
    let env = Env::new();
    let (sid, fp) = fresh_session(&env, vec![], &[]).await;
    {
        let mut c = env.sql().await;
        let mut s = Seed::new(&mut c, &sid);
        s.user("loop").await;
        s.run("r2", "turn-1", 2, &fp, "running", None).await;
        s.finish().await;
    }
    let mut cfg = env.config(env.agents(&[]));
    cfg.runtime.max_resume_attempts = 2;
    let gw = ScriptedGateway::new();
    let o = build(cfg, &gw, vec![]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let r = o.sessions().result(&alice(), &sid, "turn-1").await.unwrap();
    assert_eq!(r.status, RunStatus::Interrupted);
    assert_eq!(r.attempt, 2, "no attempt beyond the cap");
    assert_eq!(r.error.unwrap().code, "RECOVERY_ATTEMPTS_EXHAUSTED");
    assert_eq!(gw.call_count(), 0);
    o.shutdown().await.unwrap();

    // Restart không thử lại vô hạn.
    let gw = ScriptedGateway::new();
    let mut cfg = env.config(env.agents(&[]));
    cfg.runtime.max_resume_attempts = 2;
    let o = build(cfg, &gw, vec![]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        o.sessions()
            .result(&alice(), &sid, "turn-1")
            .await
            .unwrap()
            .attempt,
        2
    );
    assert_eq!(gw.call_count(), 0);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_crash_loop_stops_after_the_configured_number_of_attempts() {
    let env = Env::new();
    let (sid, fp) = fresh_session(&env, vec![], &[]).await;
    {
        let mut c = env.sql().await;
        let mut s = Seed::new(&mut c, &sid);
        s.user("loop").await;
        s.run("r0", "turn-1", 0, &fp, "running", None).await;
        s.finish().await;
    }
    // Mỗi lần khởi động: attempt mới bị "crash" (gateway chặn rồi engine bị drop trong lúc
    // run còn running qua SQL) — mô phỏng bằng cách đánh dấu lại running sau shutdown.
    for expected_attempt in 1..=2 {
        let mut cfg = env.config(env.agents(&[]));
        cfg.runtime.max_resume_attempts = 2;
        let gw = ScriptedGateway::new();
        gw.hold();
        let o = build(cfg, &gw, vec![]).await.unwrap();
        wait_until(|| gw.call_count() == 1).await;
        let r = o.sessions().result(&alice(), &sid, "turn-1").await.unwrap();
        assert_eq!(r.attempt, expected_attempt);
        o.shutdown().await.unwrap();
        // Process "chết" trước khi shutdown kịp ghi: run lại ở trạng thái running.
        let mut c = env.sql().await;
        sqlx::query(
            "UPDATE agent_runs SET status = 'running', error_code = NULL, error_message = NULL, \
             finished_at = NULL WHERE session_id = ?1 AND resume_attempt = ?2",
        )
        .bind(&sid)
        .bind(expected_attempt)
        .execute(&mut c)
        .await
        .unwrap();
    }
    let mut cfg = env.config(env.agents(&[]));
    cfg.runtime.max_resume_attempts = 2;
    let gw = ScriptedGateway::new();
    let o = build(cfg, &gw, vec![]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let r = o.sessions().result(&alice(), &sid, "turn-1").await.unwrap();
    assert_eq!(r.attempt, 2);
    assert_eq!(r.status, RunStatus::Interrupted);
    assert_eq!(r.error.unwrap().code, "RECOVERY_ATTEMPTS_EXHAUSTED");
    assert_eq!(gw.call_count(), 0);
    o.shutdown().await.unwrap();
}

pub(super) async fn stale_with_fingerprint_of(env: &Env, endpoint: &str) -> String {
    let gw = ScriptedGateway::new();
    let o = build(
        env.config_with(env.agents(&[]), endpoint, "key-1"),
        &gw,
        vec![],
    )
    .await
    .unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let fp = fingerprint_of(DEFAULT_ENDPOINT);
    o.shutdown().await.unwrap();
    let mut c = env.sql().await;
    let mut s = Seed::new(&mut c, &sid);
    s.user("hi").await;
    s.run("r0", "turn-1", 0, &fp, "running", None).await;
    s.finish().await;
    sid
}

#[tokio::test]
async fn changed_routing_identity_blocks_recovery_but_reads_stay_truthful() {
    let env = Env::new();
    let sid = stale_with_fingerprint_of(&env, "http://127.0.0.1:9/v1").await;

    let gw = ScriptedGateway::new();
    gw.push_text("never");
    let o = build(
        env.config_with(env.agents(&[]), "http://127.0.0.1:10/v1", "key-1"),
        &gw,
        vec![],
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let r = o.sessions().result(&alice(), &sid, "turn-1").await.unwrap();
    assert_eq!(r.status, RunStatus::Interrupted);
    assert_eq!(r.attempt, 0);
    let e = r.error.unwrap();
    assert_eq!(e.code, "PROVIDER_CONFIG_CHANGED");
    assert!(
        !e.message.contains("127.0.0.1"),
        "no endpoint in messages: {}",
        e.message
    );
    assert_eq!(gw.call_count(), 0);

    // Turn mới sau restart dùng cấu hình hiện hành (fingerprint mới ghi vào attempt mới).
    let t = o
        .sessions()
        .submit(&alice(), &sid, "new turn")
        .await
        .unwrap();
    let r = wait_terminal(&o, &sid, &t.turn_id).await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    o.shutdown().await.unwrap();
}
