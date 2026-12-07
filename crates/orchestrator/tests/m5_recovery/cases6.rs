use super::*;

#[tokio::test]
async fn cancel_waiting_run() {
    use orchestrator::GatewayError;
    let env = Env::new();
    let gw = ScriptedGateway::new();
    // Turn 1: root tự rơi vào waiting_retry (không có worker trong bộ nhớ).
    gw.push_error(GatewayError::Timeout);
    // Turn 2: root gọi subagent, subagent rơi vào waiting_retry -> hủy root phải hủy cả child đang chờ.
    gw.push_tool_calls("", vec![("c1", "subagent", sub_new("child job"))]);
    gw.push_error(GatewayError::Timeout);

    let mut cfg = env.config(env.agents(&["subagent"]));
    cfg.set_fast_retries(0);
    let o = build(cfg, &gw, vec![]).await.unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();

    // 1. Hủy root đang ở waiting_retry (không còn worker).
    let t1 = o
        .sessions()
        .submit(&alice(), &sid, "root wait")
        .await
        .unwrap();
    let r1 = wait_terminal(&o, &sid, &t1.turn_id).await;
    assert_eq!(r1.status, RunStatus::WaitingRetry);
    o.sessions().cancel(&alice(), &sid).await.unwrap();
    let r1_cancelled = o
        .sessions()
        .result(&alice(), &sid, &t1.turn_id)
        .await
        .unwrap();
    assert_eq!(r1_cancelled.status, RunStatus::Cancelled);
    assert!(r1_cancelled.next_attempt_at.is_none());

    // 2. Hủy root khi child đang ở waiting_retry -> cả hai đều Cancelled.
    let t2 = o
        .sessions()
        .submit(&alice(), &sid, "delegate wait")
        .await
        .unwrap();
    wait_until(|| gw.call_count() == 3).await;
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let child_sid = loop {
        let mut c = env.sql().await;
        let row: Option<String> =
            sqlx::query_scalar("SELECT session_id FROM agent_runs WHERE status = 'waiting_retry'")
                .fetch_optional(&mut c)
                .await
                .unwrap();
        if let Some(csid) = row {
            break csid;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "child not in waiting_retry"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    };

    o.sessions().cancel(&alice(), &sid).await.unwrap();
    let r2_cancelled = wait_terminal(&o, &sid, &t2.turn_id).await;
    assert_eq!(r2_cancelled.status, RunStatus::Cancelled);

    let mut c = env.sql().await;
    let child_status: String =
        sqlx::query_scalar("SELECT status FROM agent_runs WHERE session_id = ?1")
            .bind(&child_sid)
            .fetch_one(&mut c)
            .await
            .unwrap();
    assert_eq!(child_status, "cancelled");
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn resume_blocked_on_config_change() {
    use orchestrator::GatewayError;
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_error(GatewayError::Auth);
    gw.push_text("should not run");

    let mut cfg = env.config(env.agents(&[]));
    cfg.set_fast_retries(0);
    let o1 = build(cfg, &gw, vec![]).await.unwrap();
    let sid = o1.sessions().create(&alice(), "root").await.unwrap();
    let turn = o1
        .sessions()
        .submit(&alice(), &sid, "check config")
        .await
        .unwrap();

    let r_wait = wait_terminal(&o1, &sid, &turn.turn_id).await;
    assert_eq!(r_wait.status, RunStatus::WaitingUser);
    o1.shutdown().await.unwrap();

    // Đổi routing (model-x -> model-z) rồi mở lại và gọi resume_waiting -> phải chặn với PROVIDER_CONFIG_CHANGED.
    let mut cfg2 = env.config(vec![env.root("model-z", &[]), env.reviewer(&[])]);
    cfg2.set_fast_retries(0);
    let o2 = build(cfg2, &gw, vec![]).await.unwrap();
    let refused = o2
        .sessions()
        .resume_waiting(&alice(), &sid)
        .await
        .unwrap_err();
    assert!(
        refused.message().contains("blocked or exhausted"),
        "a blocked resume must not report success: {refused:?}"
    );

    let r_blocked = o2
        .sessions()
        .result(&alice(), &sid, &turn.turn_id)
        .await
        .unwrap();
    assert_eq!(r_blocked.status, RunStatus::Interrupted);
    assert_eq!(
        r_blocked.error.as_ref().map(|e| e.code.as_str()),
        Some("PROVIDER_CONFIG_CHANGED")
    );
    o2.shutdown().await.unwrap();
}

#[tokio::test]
async fn steps_cap_across_attempts() {
    use orchestrator::GatewayError;
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (echo, _) = Probe::new("echo", ToolEffect::ReadOnly, Behavior::Echo);

    // Attempt 0: chạy 2 tool steps rồi ở step 3 gặp Timeout -> waiting_retry
    gw.push_tool_calls("", vec![("e1", "echo", json!({"text": "1"}))]);
    gw.push_tool_calls("", vec![("e2", "echo", json!({"text": "2"}))]);
    gw.push_error(GatewayError::Timeout);
    // Attempt 1 (sau khi resume): chạy thêm 1 tool step (tổng turn_steps = 3 == max_steps)
    gw.push_tool_calls("", vec![("e3", "echo", json!({"text": "3"}))]);
    // Step kế phải bị ép capped (không truyền tools, có STEP_LIMIT_GUIDANCE)
    gw.push_text("capped summary across attempts");

    let root = env.root("model-x", &["echo"]).with_steps(3);
    let mut cfg = env.config(vec![root, env.reviewer(&[])]);
    cfg.set_fast_retries(0);
    let o = build(cfg, &gw, vec![echo]).await.unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();

    tokio::time::pause();
    let turn = o
        .sessions()
        .submit(&alice(), &sid, "run capped")
        .await
        .unwrap();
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
    assert_eq!(r.attempt, 1);
    assert_eq!(r.output.as_deref(), Some("capped summary across attempts"));

    let reqs = gw.requests();
    let last_req = reqs.last().unwrap();
    assert!(
        last_req.tools.is_empty(),
        "final request at turn_steps == max_steps must strip tools"
    );
    assert!(
        last_req.messages.iter().any(|m| m
            .text
            .contains("The step limit for this task has been reached")),
        "final request must include STEP_LIMIT_GUIDANCE"
    );
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn cancel_video_within_grace() {
    let env = Env::new();
    let (slow_video, runs) = Probe::new(
        "video_create",
        ToolEffect::Mutating,
        Behavior::Ignore(Duration::from_secs(600)),
    );
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("v1", "video_create", json!({"text": "render"}))]);
    gw.push_text("never");

    let mut cfg = env.config(env.agents(&["video_create"]));
    cfg.runtime.tool_timeout = Duration::from_secs(1200);
    let o = build(cfg, &gw, vec![slow_video]).await.unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let turn = o
        .sessions()
        .submit(&alice(), &sid, "render video")
        .await
        .unwrap();
    wait_until(|| runs.load(Ordering::SeqCst) == 1).await;

    tokio::time::pause();
    let virtual_start = tokio::time::Instant::now();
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
            "cancel_video_within_grace stuck: {res:?}"
        );
        tokio::time::sleep(Duration::from_secs(1)).await;
    };
    assert_eq!(r.status, RunStatus::Cancelled, "{r:?}");
    let virtual_elapsed = virtual_start.elapsed();
    assert!(
        virtual_elapsed >= Duration::from_secs(30) && virtual_elapsed <= Duration::from_secs(35),
        "non-cooperative video must be stopped at the 30s grace boundary: {virtual_elapsed:?}"
    );
    assert_eq!(r.error.as_ref().map(|e| e.code.as_str()), Some("CANCELLED"));
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn shutdown_completes_with_slow_tool() {
    let env = Env::new();
    let (slow_tool, runs) = Probe::new(
        "video_create",
        ToolEffect::Mutating,
        Behavior::Ignore(Duration::from_secs(600)),
    );
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("v1", "video_create", json!({"text": "render"}))]);
    gw.push_text("never");

    let mut cfg = env.config(env.agents(&["video_create"]));
    cfg.runtime.tool_timeout = Duration::from_secs(1200);
    cfg.runtime.shutdown_drain = Duration::from_millis(50);
    cfg.runtime.shutdown_grace = Duration::from_secs(30);
    let o = build(cfg, &gw, vec![slow_tool]).await.unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let turn = o
        .sessions()
        .submit(&alice(), &sid, "render video")
        .await
        .unwrap();
    wait_until(|| runs.load(Ordering::SeqCst) == 1).await;

    let _ = turn;
    tokio::time::pause();
    o.shutdown()
        .await
        .expect("shutdown must complete within grace when slow tool is force-dropped at 20s");
    let mut c = env.sql().await;
    assert_eq!(
        one(
            &mut c,
            "SELECT status FROM agent_runs WHERE session_id = ?1",
            &sid
        )
        .await,
        "interrupted"
    );
}
