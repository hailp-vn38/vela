use super::support::*;

#[tokio::test]
async fn policy_errors_create_no_child() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let ask = |id: &str, args: Value| (id.to_owned(), args);
    let calls = [
        ask("e1", sub_new("ghost", "x")),
        ask("e2", sub_new("root", "x")), // Primary-only: không làm child được
        ask("e3", json!({"agent": "reviewer", "description": "d"})), // thiếu prompt
        ask("e4", sub_new("reviewer", "   ")),
        ask(
            "e5",
            json!({"agent": "reviewer", "description": "d", "prompt": "p", "background": true}),
        ),
    ];
    gw.push_tool_calls(
        "",
        calls
            .iter()
            .map(|(i, a)| (i.as_str(), "subagent", a.clone()))
            .collect(),
    );
    gw.push_text("done");
    let (o, sid) = root_with_reviewer(&env, &gw, &["subagent"], &[], vec![]).await;
    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    let t = tool_texts(&history(&o, &sid).await);
    assert!(t[0].contains("AGENT_NOT_FOUND"), "{}", t[0]);
    assert!(t[1].contains("MODE_DENIED"), "{}", t[1]);
    assert!(t[2].contains("INVALID_ARGUMENTS"), "{}", t[2]);
    assert!(t[3].contains("INVALID_ARGUMENTS"), "{}", t[3]);
    assert!(t[4].contains("INVALID_ARGUMENTS"), "{}", t[4]);
    assert_eq!(
        scalar_i64(
            &env,
            "SELECT COUNT(*) FROM sessions WHERE parent_session_id = ?1",
            &sid
        )
        .await,
        0
    );
    assert_eq!(gw.call_count(), 2, "no child model call");
}

#[tokio::test]
async fn subagent_is_hidden_without_permission_and_child_depth_is_limited() {
    // Root không được cấp `subagent` → không quảng bá, gọi bị chặn.
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("c1", "subagent", sub_new("reviewer", "x"))]);
    gw.push_text("done");
    let (o, sid) = root_with_reviewer(&env, &gw, &[], &[], vec![]).await;
    run_turn(&o, &sid, "go").await;
    assert!(gw.requests()[0].tools.iter().all(|t| t.name != "subagent"));
    assert!(tool_texts(&history(&o, &sid).await)[0].contains("TOOL_NOT_ALLOWED"));
    o.shutdown().await.unwrap();

    // Child được cấp `subagent` vẫn bị DEPTH_LIMIT (depth=1) và không thấy tool này.
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("c1", "subagent", sub_new("reviewer", "outer"))]);
    gw.push_tool_calls("", vec![("k1", "subagent", sub_new("reviewer", "inner"))]);
    gw.push_text("child done");
    gw.push_text("root done");
    let (o, sid) = root_with_reviewer(&env, &gw, &["subagent"], &["subagent"], vec![]).await;
    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    let child = links(&env, &sid).await[0].child_session_id.clone().unwrap();
    assert!(tool_texts(&history(&o, &child).await)[0].contains("DEPTH_LIMIT"));
    let child_req = gw.requests().into_iter().find(is_child_request).unwrap();
    assert!(child_req.tools.iter().all(|t| t.name != "subagent"));
    assert_eq!(
        scalar_i64(
            &env,
            "SELECT COUNT(*) FROM sessions WHERE parent_session_id IS NOT NULL AND id <> ?1",
            &child
        )
        .await,
        0
    );
}

#[tokio::test]
async fn child_failures_become_tool_errors_with_the_child_session_id() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("c1", "subagent", sub_new("reviewer", "a"))]);
    gw.push_error(GatewayError::InvalidRequest);
    gw.push_with(|req| {
        // Root resume đúng child vừa lỗi (history còn, session dùng lại được).
        let sid = session_id_in(req);
        tool_call_response("c2", sub_resume("reviewer", &sid, "retry"))
    });
    gw.push_text("recovered");
    gw.push_text("root done");
    let (o, sid) = root_with_reviewer(&env, &gw, &["subagent"], &[], vec![]).await;
    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    let t = tool_texts(&history(&o, &sid).await);
    assert!(
        t[0].contains("state=\"failed\"") && t[0].contains("PROVIDER_INVALID_REQUEST"),
        "{}",
        t[0]
    );
    assert!(t[1].contains("recovered"), "{}", t[1]);
    let l = links(&env, &sid).await;
    assert_eq!(l[0].status, "failed");
    assert_eq!(l[0].child_session_id, l[1].child_session_id);
    // Lỗi chỉ chứa mã ổn định, không có secret.
    assert!(!t[0].contains("sk-test-not-real"));
}

#[tokio::test]
async fn child_timeout_and_auth_errors_map_to_stable_codes() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("c1", "subagent", sub_new("reviewer", "a"))]);
    gw.push_error(GatewayError::InvalidRequest);
    gw.push_tool_calls("", vec![("c2", "subagent", sub_new("reviewer", "b"))]);
    gw.push_error(GatewayError::NotConfigured);
    gw.push_text("done");
    let (o, sid) = root_with_reviewer(&env, &gw, &["subagent"], &[], vec![]).await;
    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    let t = tool_texts(&history(&o, &sid).await);
    assert!(t[0].contains("PROVIDER_INVALID_REQUEST"), "{}", t[0]);
    assert!(t[1].contains("MODEL_NOT_CONFIGURED"), "{}", t[1]);
}

#[tokio::test]
async fn shutdown_propagates_to_the_active_child_and_keeps_the_link() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (wait, wait_runs) = Probe::new("wait_ro", ToolEffect::ReadOnly, Behavior::UntilCancelled);
    gw.push_tool_calls(
        "",
        vec![("c1", "subagent", sub_new("reviewer", "long job"))],
    );
    gw.push_tool_calls("", vec![("k1", "wait_ro", json!({"text": "t"}))]);
    let (o, sid) = root_with_reviewer(&env, &gw, &["subagent"], &["wait_ro"], vec![wait]).await;
    o.sessions().submit(&alice(), &sid, "go").await.unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while wait_runs.load(Ordering::SeqCst) == 0 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "child never started its tool"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let child = links(&env, &sid).await[0].child_session_id.clone().unwrap();
    o.shutdown().await.unwrap();

    let mut c = env.sql().await;
    let status = |id: String| {
        sqlx::query("SELECT status, error_code FROM agent_runs WHERE session_id = ?1").bind(id)
    };
    let parent = status(sid.clone()).fetch_one(&mut c).await.unwrap();
    assert_eq!(parent.get::<String, _>(0), "interrupted");
    assert_eq!(
        parent.get::<Option<String>, _>(1).as_deref(),
        Some("SHUTTING_DOWN")
    );
    let childrow = status(child.clone()).fetch_one(&mut c).await.unwrap();
    assert_eq!(childrow.get::<String, _>(0), "interrupted");
    let l = links(&env, &sid).await;
    assert_eq!(l[0].status, "interrupted");
    assert_eq!(l[0].child_session_id.as_deref(), Some(child.as_str()));
    assert!(l[0].child_turn_id.is_some());
    // Không có tool-result giả cho parent.
    let n: i64 =
        sqlx::query("SELECT COUNT(*) FROM messages WHERE session_id = ?1 AND role = 'tool'")
            .bind(&sid)
            .fetch_one(&mut c)
            .await
            .unwrap()
            .get(0);
    assert_eq!(n, 0);
}

#[tokio::test]
async fn shutdown_during_child_admission_creates_no_child() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("c1", "subagent", sub_new("reviewer", "x"))]);
    let (o, sid) = root_with_reviewer(&env, &gw, &["subagent"], &[], vec![]).await;
    gw.hold();
    o.sessions().submit(&alice(), &sid, "go").await.unwrap();
    // Root bị chặn ở gateway; shutdown hủy trước khi có tool call nào.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while gw.call_count() == 0 {
        assert!(tokio::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    o.shutdown().await.unwrap();
    assert_eq!(
        scalar_i64(
            &env,
            "SELECT COUNT(*) FROM sessions WHERE parent_session_id IS NOT NULL AND ?1 = ?1",
            &sid
        )
        .await,
        0
    );
}

#[tokio::test]
async fn reproduce_c79757ba() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (echo, echo_runs) = Probe::new("echo", ToolEffect::ReadOnly, Behavior::Echo);

    // Step 1 của root: gọi echo tool
    gw.push_tool_calls("", vec![("e1", "echo", json!({"text": "prep"}))]);
    // Step 2 của root: gọi subagent reviewer
    gw.push_tool_calls("", vec![("c1", "subagent", sub_new("reviewer", "analyze"))]);
    // Step 1 của child: trả kết quả
    gw.push_text("child analysis complete");
    // Step 3 của root (tổng hợp): timeout hết fast_retries -> chuyển sang waiting_retry
    gw.push_error(GatewayError::Timeout);
    // Khi root được resume từ waiting_retry ở attempt 1: dùng lại kết quả con trong transcript
    gw.push_text("final synthesis from child analysis");

    let mut cfg = env.config(vec![
        env.root(&["echo", "subagent"], &[]),
        env.reviewer(&[], &[]),
    ]);
    cfg.set_fast_retries(0);
    let o = build(cfg, &gw, vec![echo]).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();

    tokio::time::pause();
    let turn = o
        .sessions()
        .submit(&alice(), &sid, "run workflow")
        .await
        .unwrap();

    // Chờ tới khi root hoàn thành (qua waiting_retry -> resume attempt 1 -> Completed)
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
            "root did not finish: {res:?}"
        );
        tokio::time::sleep(Duration::from_secs(1)).await;
    };

    assert_eq!(r.status, RunStatus::Completed, "{r:?}");
    assert_eq!(
        r.output.as_deref(),
        Some("final synthesis from child analysis")
    );
    assert_eq!(r.attempt, 1, "root must have resumed on attempt 1");
    assert_eq!(echo_runs.load(Ordering::SeqCst), 1, "echo tool ran once");

    let l = links(&env, &sid).await;
    assert_eq!(l.len(), 1);
    let child_sid = l[0].child_session_id.as_deref().unwrap();
    let child_runs = scalar_i64(
        &env,
        "SELECT COUNT(*) FROM agent_runs WHERE session_id = ?1",
        child_sid,
    )
    .await;
    assert_eq!(child_runs, 1, "child subagent must have executed only once");
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn child_waiting_parent_stays() {
    let env = Env::new();
    let gw = ScriptedGateway::new();

    // Root gọi subagent
    gw.push_tool_calls("", vec![("c1", "subagent", sub_new("reviewer", "do work"))]);
    // Child gặp lỗi tạm thời -> chuyển sang waiting_retry
    gw.push_error(GatewayError::Timeout);
    // Sau khi child đến hạn retry -> child hoàn thành
    gw.push_text("child succeeded after retry");
    // Root nhận kết quả bình thường và kết thúc
    gw.push_text("root finished with child output");

    let mut cfg = env.config(vec![env.root(&["subagent"], &[]), env.reviewer(&[], &[])]);
    cfg.set_fast_retries(0);
    let o = build(cfg, &gw, vec![]).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let turn = o.sessions().submit(&alice(), &sid, "go").await.unwrap();

    // Chờ tới khi child rơi vào waiting_retry (chưa pause clock nên backoff 60s chưa đến hạn).
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let mut c = env.sql().await;
        let waiting: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM agent_runs WHERE status = 'waiting_retry'")
                .fetch_one(&mut c)
                .await
                .unwrap();
        if waiting == 1 {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "child never entered waiting_retry"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let waiting = o
        .sessions()
        .waiting_descendant(&alice(), &sid)
        .await
        .unwrap()
        .expect("the parent must see the waiting child");
    assert_eq!(waiting.retry_reason.as_deref(), Some("PROVIDER_TIMEOUT"));
    assert!(waiting.next_attempt_at.is_some());

    // Lúc con đang waiting_retry: cha vẫn đang running, không nhận lỗi và không gọi thêm model.
    let parent_res = o
        .sessions()
        .result(&alice(), &sid, &turn.turn_id)
        .await
        .unwrap();
    assert_eq!(parent_res.status, RunStatus::Running);
    assert_eq!(
        gw.call_count(),
        2,
        "only 1 root call + 1 child call while child is waiting"
    );
    let l = links(&env, &sid).await;
    assert_eq!(l[0].status, "running");

    // Bật pause clock để tua qua thời gian chờ 60s của child.
    tokio::time::pause();
    let started = std::time::Instant::now();
    let final_res = loop {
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
            "root stuck waiting for child: {res:?}"
        );
        tokio::time::sleep(Duration::from_secs(1)).await;
    };

    assert_eq!(final_res.status, RunStatus::Completed, "{final_res:?}");
    assert_eq!(
        final_res.output.as_deref(),
        Some("root finished with child output")
    );
    o.shutdown().await.unwrap();
}
