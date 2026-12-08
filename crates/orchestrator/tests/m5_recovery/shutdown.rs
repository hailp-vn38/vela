use super::*;

#[tokio::test]
async fn racing_submits_during_shutdown_are_either_rejected_or_fully_accounted_for() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let o = Arc::new(
        build(env.config(env.agents(&[])), &gw, vec![])
            .await
            .unwrap(),
    );
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let submit = {
        let o = o.clone();
        let sid = sid.clone();
        tokio::spawn(async move { o.sessions().submit(&alice(), &sid, "racing").await })
    };
    o.shutdown().await.unwrap();
    let accepted = submit.await.unwrap();
    let mut c = env.sql().await;
    let running = count(
        &mut c,
        "SELECT COUNT(*) FROM agent_runs WHERE session_id = ?1 AND status = 'running'",
        &sid,
    )
    .await;
    assert_eq!(running, 0, "no claim is left running without an owner");
    let runs = count(
        &mut c,
        "SELECT COUNT(*) FROM agent_runs WHERE session_id = ?1",
        &sid,
    )
    .await;
    match accepted {
        Ok(_) => assert_eq!(runs, 1),
        Err(e) => {
            assert_eq!(e.code(), ErrorCode::ShuttingDown);
            assert_eq!(runs, 0, "a rejected submit commits nothing");
        }
    }
}

#[tokio::test]
async fn shutdown_drain_lets_an_in_flight_run_finish_before_cancelling() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_delayed(
        Duration::from_millis(300),
        ModelResponse {
            text: "finished during drain".into(),
            finish_reason: "end_turn".into(),
            tool_calls: Vec::new(),
            usage: None,
        },
    );
    let mut cfg = env.config(env.agents(&[]));
    cfg.runtime.shutdown_drain = Duration::from_secs(5);
    let o = build(cfg, &gw, vec![]).await.unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let t = o.sessions().submit(&alice(), &sid, "slow").await.unwrap();
    wait_until(|| gw.call_count() == 1).await;
    o.shutdown().await.unwrap();
    drop(o);
    let o = build(env.config(env.agents(&[])), &ScriptedGateway::new(), vec![])
        .await
        .unwrap();
    let r = o
        .sessions()
        .result(&alice(), &sid, &t.turn_id)
        .await
        .unwrap();
    assert_eq!(
        r.status,
        RunStatus::Completed,
        "drained, not interrupted: {r:?}"
    );
    assert_eq!(r.output.as_deref(), Some("finished during drain"));
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn shutdown_drain_expiry_falls_back_to_cooperative_cancel() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let mut cfg = env.config(env.agents(&[]));
    cfg.runtime.shutdown_drain = Duration::from_millis(100);
    let o = build(cfg, &gw, vec![]).await.unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    gw.hold();
    let t = o.sessions().submit(&alice(), &sid, "stuck").await.unwrap();
    wait_until(|| gw.call_count() == 1).await;
    let started = tokio::time::Instant::now();
    o.shutdown().await.unwrap();
    assert!(
        started.elapsed() >= Duration::from_millis(100),
        "drain was honoured"
    );
    gw.release();
    drop(o);
    let o2 = build(env.config(env.agents(&[])), &gw, vec![])
        .await
        .unwrap();
    // Attempt bị ngắt được phục hồi (không mất turn).
    let r = wait_terminal(&o2, &sid, &t.turn_id).await;
    assert_eq!(r.status, RunStatus::Completed, "{r:?}");
    assert_eq!(r.attempt, 1);
    o2.shutdown().await.unwrap();
}

#[tokio::test]
async fn at41_forced_shutdown_releases_owner_without_replaying_unknown_mutation() {
    let env = Env::new();
    let (mt, runs) = Probe::new(
        "mt",
        ToolEffect::Mutating,
        Behavior::Ignore(Duration::from_secs(10)),
    );
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("c1", "mt", json!({"text": "a"}))]);
    gw.push_text("never");
    let mut cfg = env.config(env.agents(&["mt"]));
    // The tool is abandoned at half the grace; the other half records the interrupted run and
    // releases the store, which a loaded CI runner needs more than 100ms for.
    cfg.runtime.shutdown_grace = Duration::from_secs(2);
    let o = build(cfg, &gw, vec![mt.clone()]).await.unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let t = o.sessions().submit(&alice(), &sid, "go").await.unwrap();
    wait_until(|| runs.load(Ordering::SeqCst) == 1).await;

    o.shutdown()
        .await
        .expect("forced cancellation fits short shutdown grace");
    drop(o);
    let (mt3, mt3_runs) = Probe::new("mt", ToolEffect::Mutating, Behavior::Echo);
    let o3 = build(
        env.config(env.agents(&["mt"])),
        &ScriptedGateway::new(),
        vec![mt3],
    )
    .await
    .unwrap();
    let r = o3
        .sessions()
        .result(&alice(), &sid, &t.turn_id)
        .await
        .unwrap();
    assert_eq!(r.status, RunStatus::Interrupted, "{r:?}");
    assert_eq!(
        r.error.as_ref().map(|e| e.code.as_str()),
        Some("TOOL_OUTCOME_UNKNOWN")
    );
    assert_eq!(
        mt3_runs.load(Ordering::SeqCst),
        0,
        "unknown mutation must not replay"
    );
    o3.shutdown().await.unwrap();
}

#[tokio::test]
async fn at50_second_build_succeeds_only_after_a_safe_release() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let first = build(env.config(env.agents(&[])), &gw, vec![])
        .await
        .unwrap();
    let denied = build(env.config(env.agents(&[])), &gw, vec![])
        .await
        .err()
        .unwrap();
    assert_eq!(denied.code(), ErrorCode::StoreAlreadyOwned);
    first.shutdown().await.unwrap();
    let second = build(env.config(env.agents(&[])), &gw, vec![])
        .await
        .unwrap();
    second.shutdown().await.unwrap();
}

#[tokio::test]
async fn runtime_config_validates_max_resume_attempts() {
    let env = Env::new();
    for bad in [0u32, 101] {
        let mut cfg = env.config(env.agents(&[]));
        cfg.runtime.max_resume_attempts = bad;
        let e = build(cfg, &ScriptedGateway::new(), vec![])
            .await
            .err()
            .unwrap();
        assert_eq!(
            e.reason().map(|r| r.as_str()),
            Some("INVALID_RUNTIME_CONFIG")
        );
    }
    for ok in [1u32, 10, 100] {
        let mut cfg = env.config(env.agents(&[]));
        cfg.runtime.max_resume_attempts = ok;
        let o = build(cfg, &ScriptedGateway::new(), vec![]).await.unwrap();
        o.shutdown().await.unwrap();
    }
}

#[tokio::test]
async fn blocked_child_blocks_the_parent_and_one_resolution_resumes_both() {
    let env = Env::new();
    let (mt, mt_runs) = Probe::new("mt", ToolEffect::Mutating, Behavior::Echo);
    let agents = || vec![env.root("model-x", &["subagent"]), env.reviewer(&["mt"])];
    let (sid, fp) = {
        let o = build(
            env.config(agents()),
            &ScriptedGateway::new(),
            vec![mt.clone()],
        )
        .await
        .unwrap();
        let sid = o.sessions().create(&alice(), "root").await.unwrap();
        let fp = fingerprint_of(DEFAULT_ENDPOINT);
        o.shutdown().await.unwrap();
        (sid, fp)
    };
    {
        let mut c = env.sql().await;
        sqlx::query(
            "INSERT INTO sessions(id, parent_session_id, agent_id, owner_id, workspace_id) \
             VALUES('child-1', ?1, 'reviewer', 'alice', 'ws1')",
        )
        .bind(&sid)
        .execute(&mut c)
        .await
        .unwrap();
        let mut child = Seed::new(&mut c, "child-1").for_reviewer();
        child.user("review the change").await;
        child
            .run("cr0", "child-turn", 0, &fp, "running", None)
            .await;
        let a = child.assistant_calls("cr0", &[("k1", "mt")]).await;
        child
            .invocation("cr0", &a, "inv-mt", "k1", "mt", "running")
            .await;
        child.finish().await;
        let mut parent = Seed::new(&mut c, &sid);
        parent.user("delegate").await;
        parent.run("r0", "turn-1", 0, &fp, "running", None).await;
        let a = parent.assistant_calls("r0", &[("c1", "subagent")]).await;
        parent
            .invocation("r0", &a, "inv-sub", "c1", "subagent", "running")
            .await;
        parent.finish().await;
        sqlx::query(
            "UPDATE tool_invocations SET child_session_id = 'child-1', \
             child_turn_id = 'child-turn' WHERE id = 'inv-sub'",
        )
        .execute(&mut c)
        .await
        .unwrap();
    }

    let gw = ScriptedGateway::new();
    let o = build(env.config(agents()), &gw, vec![mt]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let child = o
        .sessions()
        .result(&alice(), "child-1", "child-turn")
        .await
        .unwrap();
    assert_eq!(child.error.unwrap().code, "TOOL_OUTCOME_UNKNOWN");
    let parent = o.sessions().result(&alice(), &sid, "turn-1").await.unwrap();
    assert_eq!(parent.status, RunStatus::Interrupted);
    assert_eq!(parent.error.unwrap().code, "RECOVERY_BLOCKED");
    assert_eq!(gw.call_count(), 0);
    // Parent cũng không nhận input mới cho tới khi child được reconcile.
    assert_eq!(
        o.sessions()
            .submit(&alice(), &sid, "more")
            .await
            .unwrap_err()
            .code(),
        ErrorCode::RecoveryBlocked
    );

    gw.push_text("child final");
    gw.push_text("parent final");
    o.resolve_interrupted_invocation(
        &operator(),
        "child-1",
        "inv-mt",
        VerifiedToolResolution::ConfirmedCompleted {
            outcome: ToolOutcome {
                call_id: "k1".into(),
                content: "applied".into(),
                metadata: Value::Null,
            },
            evidence: "diff confirmed in the repository".into(),
        },
    )
    .await
    .unwrap();
    let r = wait_terminal(&o, &sid, "turn-1").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(r.attempt, 1);
    assert_eq!(r.output.as_deref(), Some("parent final"));
    let child = o
        .sessions()
        .result(&alice(), "child-1", "child-turn")
        .await
        .unwrap();
    assert_eq!((child.status, child.attempt), (RunStatus::Completed, 1));
    assert_eq!(child.output.as_deref(), Some("child final"));
    assert_eq!(
        mt_runs.load(Ordering::SeqCst),
        0,
        "the child's mutation is never replayed"
    );
    let texts = tool_texts(&history(&o, &sid).await);
    assert!(texts[0].contains("child final"), "{texts:?}");
    o.shutdown().await.unwrap();
}
