use super::support::*;

#[tokio::test]
async fn at02_at03_root_calls_reviewer_and_gets_envelope_with_session_and_text() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "",
        vec![("c1", "subagent", sub_new("reviewer", "Please review X"))],
    );
    gw.push_text("Found 3 issues");
    gw.push_text("root done: 3 issues");
    let (o, sid) = root_with_reviewer(&env, &gw, &["subagent"], &[], vec![]).await;

    let r = run_turn(&o, &sid, "review it").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(r.output.as_deref(), Some("root done: 3 issues"));

    // AT-02: child session có parent_session_id đúng; link nằm trên parent invocation.
    let l = links(&env, &sid).await;
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].status, "completed");
    let child = l[0].child_session_id.clone().expect("child link");
    let turn = l[0].child_turn_id.clone().expect("child turn link");
    let mut c = env.sql().await;
    let row = sqlx::query(
        "SELECT parent_session_id, agent_id, owner_id, workspace_id FROM sessions WHERE id = ?1",
    )
    .bind(&child)
    .fetch_one(&mut c)
    .await
    .unwrap();
    assert_eq!(
        row.get::<Option<String>, _>(0).as_deref(),
        Some(sid.as_str())
    );
    assert_eq!(row.get::<String, _>(1), "reviewer");
    assert_eq!(row.get::<String, _>(2), "alice");
    assert_eq!(row.get::<String, _>(3), "ws1");

    // Model requests: root → child → root.
    let reqs = gw.requests();
    assert_eq!(reqs.len(), 3);
    let sub = reqs[0].tools.iter().find(|t| t.name == "subagent").unwrap();
    assert!(sub.description.contains("reviewer"), "{}", sub.description);
    assert!(
        sub.input_schema["properties"].get("background").is_none(),
        "no background in the MVP schema"
    );
    // Child: history riêng (chỉ prompt), prompt của chính nó, không có `subagent` (depth 1).
    assert!(is_child_request(&reqs[1]) && !reqs[1].system.contains(ROOT_MARK));
    assert!(reqs[1].system.contains("Orchestrator base instructions"));
    assert_eq!(reqs[1].messages.len(), 1);
    assert_eq!(reqs[1].messages[0].text, "Please review X");
    assert!(reqs[1].tools.iter().all(|t| t.name != "subagent"));

    // AT-03: Root nhận session_id + completed + output text từ runtime envelope.
    let seen = &reqs[2]
        .messages
        .iter()
        .rev()
        .find(|m| m.role == ModelRole::Tool)
        .unwrap()
        .text;
    assert!(seen.contains(&format!("sessionID=\"{child}\"")), "{seen}");
    assert!(seen.contains("state=\"completed\""), "{seen}");
    assert!(seen.contains("Found 3 issues"), "{seen}");
    assert_eq!(tool_texts(&history(&o, &sid).await), vec![seen.clone()]);

    // Child history đọc được, final của đúng child turn.
    let ch = history(&o, &child).await;
    assert_eq!(ch.len(), 2);
    assert_eq!(ch[0].text, "Please review X");
    assert_eq!(ch[1].text, "Found 3 issues");
    let cr = o.sessions().result(&alice(), &child, &turn).await.unwrap();
    assert_eq!(cr.status, RunStatus::Completed);
    assert_eq!(cr.output.as_deref(), Some("Found 3 issues"));

    // Subagent không tạo Task: delegation chỉ dùng `sessions`, không có bảng riêng cho child.
    let tables: Vec<String> = sqlx::query("SELECT name FROM sqlite_master WHERE type='table'")
        .fetch_all(&mut c)
        .await
        .unwrap()
        .iter()
        .map(|r| r.get(0))
        .collect();
    assert!(!tables.iter().any(|t| t == "child_sessions"), "{tables:?}");
    let task_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tasks")
        .fetch_one(&mut c)
        .await
        .unwrap();
    assert_eq!(task_rows, 0);
}

#[tokio::test]
async fn at04_unexpected_format_is_not_rejected_and_root_decides() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "",
        vec![("c1", "subagent", sub_new("reviewer", "Reply as JSON"))],
    );
    gw.push_text("sure! {not json at all");
    gw.push_text("the reviewer ignored the format; I will report that");
    let (o, sid) = root_with_reviewer(&env, &gw, &["subagent"], &[], vec![]).await;

    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Completed);
    // Runtime không tự reject/retry: đúng 3 lượt model, Root nhận nguyên văn.
    assert_eq!(gw.call_count(), 3);
    assert!(tool_texts(&history(&o, &sid).await)[0].contains("sure! {not json at all"));
    assert_eq!(links(&env, &sid).await.len(), 1);
}

#[tokio::test]
async fn at05_followup_reuses_child_history_with_new_invocation_and_run() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    // Follow-up trong cùng một Root turn; prompt **giống hệt** lần đầu (AT-38).
    gw.push_tool_calls(
        "",
        vec![("c1", "subagent", sub_new("reviewer", "same prompt"))],
    );
    gw.push_text("answer one");
    gw.push_with(|req| {
        tool_call_response(
            "c2",
            sub_resume("reviewer", &session_id_in(req), "same prompt"),
        )
    });
    gw.push_text("answer two");
    gw.push_text("root done");
    let (o, sid) = root_with_reviewer(&env, &gw, &["subagent"], &[], vec![]).await;

    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);

    let l = links(&env, &sid).await;
    assert_eq!(l.len(), 2, "mỗi lần gọi là một parent invocation mới");
    assert_eq!(l[0].child_session_id, l[1].child_session_id);
    assert_ne!(
        l[0].child_turn_id, l[1].child_turn_id,
        "prompt trùng ≠ cùng logical turn"
    );
    let child = l[0].child_session_id.clone().unwrap();

    // Child request thứ hai thấy toàn bộ history trước đó.
    let child_reqs: Vec<_> = gw.requests().into_iter().filter(is_child_request).collect();
    assert_eq!(child_reqs.len(), 2);
    let texts: Vec<_> = child_reqs[1]
        .messages
        .iter()
        .map(|m| m.text.as_str())
        .collect();
    assert_eq!(texts, ["same prompt", "answer one", "same prompt"]);

    // Hai child run (mỗi parent invocation một turn), mỗi run đúng final của nó.
    assert_eq!(
        scalar_i64(
            &env,
            "SELECT COUNT(*) FROM agent_runs WHERE session_id = ?1",
            &child
        )
        .await,
        2
    );
    for (link, want) in l.iter().zip(["answer one", "answer two"]) {
        let cr = o
            .sessions()
            .result(&alice(), &child, link.child_turn_id.as_ref().unwrap())
            .await
            .unwrap();
        assert_eq!(cr.output.as_deref(), Some(want));
    }
    let tools = tool_texts(&history(&o, &sid).await);
    assert!(tools[0].contains("answer one") && !tools[0].contains("answer two"));
    assert!(tools[1].contains("answer two") && !tools[1].contains("answer one"));
    assert!(tools[1].contains(&format!("sessionID=\"{child}\"")));
}

#[tokio::test]
async fn at06_cannot_resume_a_child_of_another_root_or_owner() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "",
        vec![("c1", "subagent", sub_new("reviewer", "secret task"))],
    );
    gw.push_text("secret child answer");
    gw.push_text("root A done");
    let (o, root_a) = root_with_reviewer(&env, &gw, &["subagent"], &[], vec![]).await;
    run_turn(&o, &root_a, "go").await;
    let child = links(&env, &root_a).await[0]
        .child_session_id
        .clone()
        .unwrap();
    let before = history(&o, &child).await;

    // Root B (cùng owner) cố resume child của Root A.
    let root_b = o.sessions().create(&alice(), "root").await.unwrap();
    gw.push_tool_calls(
        "",
        vec![("b1", "subagent", sub_resume("reviewer", &child, "hijack"))],
    );
    gw.push_text("root B done");
    let r = run_turn(&o, &root_b, "go").await;
    assert_eq!(r.status, RunStatus::Completed);
    let tools = tool_texts(&history(&o, &root_b).await);
    assert!(tools[0].contains("SESSION_NOT_CHILD"), "{}", tools[0]);
    assert!(!tools[0].contains("secret child answer"));
    assert_eq!(history(&o, &child).await, before, "child history untouched");
    assert!(links(&env, &root_b).await[0].child_session_id.is_none());

    // session_id không tồn tại cũng cho cùng mã (không lộ sự tồn tại).
    gw.push_tool_calls(
        "",
        vec![("b2", "subagent", sub_resume("reviewer", "no-such", "x"))],
    );
    gw.push_text("again");
    run_turn(&o, &root_b, "again").await;
    assert!(tool_texts(&history(&o, &root_b).await)[1].contains("SESSION_NOT_CHILD"));

    // Owner khác không đọc được child (ownership).
    let bob = CallerContext::new("bob", "ws1");
    let e = o
        .sessions()
        .history(&bob, &child, PageRequest::first(10))
        .await
        .unwrap_err();
    assert_eq!(e.code(), ErrorCode::PermissionDenied);
    let e = o.sessions().submit(&bob, &child, "hi").await.unwrap_err();
    assert_eq!(e.code(), ErrorCode::PermissionDenied);
}

#[tokio::test]
async fn at07_child_denied_tool_is_blocked_with_no_write() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (write, write_runs) = Probe::new("write_file", ToolEffect::Mutating, Behavior::Echo);
    let (read, read_runs) = Probe::new("read_note", ToolEffect::ReadOnly, Behavior::Echo);
    gw.push_tool_calls("", vec![("c1", "subagent", sub_new("reviewer", "do it"))]);
    // Child cố ghi dù chỉ được `read_note`; Root thì được phép `write_file`.
    gw.push_tool_calls("", vec![("k1", "write_file", json!({"text": "x"}))]);
    gw.push_text("child gave up");
    gw.push_text("root done");
    let (o, sid) = root_with_reviewer(
        &env,
        &gw,
        &["subagent", "write_file"],
        &["read_note"],
        vec![write, read],
    )
    .await;

    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(
        write_runs.load(Ordering::SeqCst),
        0,
        "denied tool must not run"
    );
    assert_eq!(read_runs.load(Ordering::SeqCst), 0);
    let child = links(&env, &sid).await[0].child_session_id.clone().unwrap();
    let ch = history(&o, &child).await;
    let tools = tool_texts(&ch);
    assert_eq!(tools.len(), 1);
    assert!(tools[0].contains("TOOL_NOT_ALLOWED"), "{}", tools[0]);
    // Child chỉ được quảng bá tool của chính nó.
    let child_req = gw.requests().into_iter().find(is_child_request).unwrap();
    let names: Vec<_> = child_req.tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["read_note"]);
    // Root không thấy lỗi tool của child trong history của nó.
    assert!(tool_texts(&history(&o, &sid).await)[0].contains("child gave up"));
    assert!(!tool_texts(&history(&o, &sid).await)[0].contains("TOOL_NOT_ALLOWED"));
}

#[tokio::test]
async fn at08_at09_child_skill_lands_in_child_history_and_denied_skill_errors() {
    let env = Env::new();
    env.add_skill("alpha", "ALPHA-BODY steps");
    env.add_skill("beta", "BETA-SECRET-BODY");
    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "",
        vec![("c1", "subagent", sub_new("reviewer", "use skills"))],
    );
    gw.push_tool_calls(
        "",
        vec![
            ("k1", "skill", json!({"id": "alpha"})),
            ("k2", "skill", json!({"id": "beta"})),
        ],
    );
    gw.push_text("child used alpha");
    gw.push_text("root done");
    let mut cfg = env.config(vec![
        env.root(&["subagent"], &[]),
        env.reviewer(&["skill"], &["alpha"]),
    ]);
    cfg.skills_dir = Some(env.skills());
    let o = build(cfg, &gw, vec![]).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();

    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    let child = links(&env, &sid).await[0].child_session_id.clone().unwrap();

    // AT-08: skill content ở child history, không chui vào Root history.
    let child_tools = tool_texts(&history(&o, &child).await);
    assert_eq!(child_tools.len(), 2);
    assert!(child_tools[0].contains("ALPHA-BODY"), "{}", child_tools[0]);
    let root_tools = tool_texts(&history(&o, &sid).await);
    assert!(root_tools.iter().all(|t| !t.contains("ALPHA-BODY")));
    // AT-09: skill bị từ chối → PERMISSION_DENIED, không lộ nội dung/metadata.
    assert!(
        child_tools[1].contains("PERMISSION_DENIED"),
        "{}",
        child_tools[1]
    );
    assert!(!child_tools[1].contains("BETA-SECRET-BODY"));

    let reqs = gw.requests();
    let child_req = reqs.iter().find(|r| is_child_request(r)).unwrap();
    assert!(child_req.system.contains("<id>alpha</id>") && !child_req.system.contains("beta"));
    assert!(!reqs[0].system.contains("alpha"), "root catalog is its own");
}
