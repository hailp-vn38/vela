use super::support::*;

#[tokio::test]
async fn child_uses_its_own_definition_and_only_the_hosts_child_ceiling() {
    // AT-39 cho child: hai session cùng agent, quyền hiệu lực của child khác nhau theo trần.
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (write, write_runs) = Probe::new("write_file", ToolEffect::Mutating, Behavior::Echo);
    let (read, _) = Probe::new("read_note", ToolEffect::ReadOnly, Behavior::Echo);
    let cfg = env.config(vec![
        env.root(&["subagent", "read_note"], &[]),
        env.reviewer(&["read_note", "write_file"], &[]),
    ]);
    let o = build(cfg, &gw, vec![write, read]).await;

    // Policy của Root chỉ thu hẹp Root: child vẫn dùng tool của chính nó (write_file chạy).
    let root_only = o
        .sessions()
        .create_with_policy(
            &alice(),
            "root",
            SessionPolicy::default().with_allowed_tools(["subagent"]),
        )
        .await
        .unwrap();
    gw.push_tool_calls("", vec![("c1", "subagent", sub_new("reviewer", "do it"))]);
    gw.push_tool_calls("", vec![("k1", "write_file", json!({"text": "x"}))]);
    gw.push_text("child done");
    gw.push_text("root done");
    let r = run_turn(&o, &root_only, "go").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(write_runs.load(Ordering::SeqCst), 1);
    let child = links(&env, &root_only).await[0]
        .child_session_id
        .clone()
        .unwrap();
    assert!(tool_texts(&history(&o, &child).await)[0].contains("write_file:x"));

    // Trần child do host đặt: write_file bị chặn, chỉ read_note được quảng bá.
    let capped = o
        .sessions()
        .create_with_policy(
            &alice(),
            "root",
            SessionPolicy::default().with_child_allowed_tools(["read_note"]),
        )
        .await
        .unwrap();
    gw.push_tool_calls("", vec![("c1", "subagent", sub_new("reviewer", "do it"))]);
    gw.push_tool_calls("", vec![("k1", "write_file", json!({"text": "y"}))]);
    gw.push_text("child done");
    gw.push_text("root done");
    let r = run_turn(&o, &capped, "go").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(
        write_runs.load(Ordering::SeqCst),
        1,
        "denied under the ceiling"
    );
    let child = links(&env, &capped).await[0]
        .child_session_id
        .clone()
        .unwrap();
    assert!(tool_texts(&history(&o, &child).await)[0].contains("TOOL_NOT_ALLOWED"));
    let child_req = gw.requests().into_iter().rfind(is_child_request).unwrap();
    let names: Vec<_> = child_req.tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["read_note"]);
}

#[tokio::test]
async fn host_cannot_submit_directly_into_a_child_session() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("c1", "subagent", sub_new("reviewer", "work"))]);
    gw.push_text("child final");
    gw.push_text("root done");
    let (o, sid) = root_with_reviewer(&env, &gw, &["subagent"], &[], vec![]).await;
    run_turn(&o, &sid, "go").await;
    let child = links(&env, &sid).await[0].child_session_id.clone().unwrap();
    let before = history(&o, &child).await;

    // Child đang rảnh vẫn không nhận input trực tiếp từ host.
    let e = o
        .sessions()
        .submit(&alice(), &child, "direct")
        .await
        .unwrap_err();
    assert_eq!(e.code(), ErrorCode::PermissionDenied);
    assert_eq!(history(&o, &child).await, before);
    assert_eq!(gw.call_count(), 3);
    // Đọc vẫn được; child vẫn resume được qua parent.
    let child_for_script = child.clone();
    gw.push_with(move |_| {
        tool_call_response("c2", sub_resume("reviewer", &child_for_script, "more"))
    });
    gw.push_text("child more");
    gw.push_text("root again");
    let r = run_turn(&o, &sid, "again").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(links(&env, &sid).await.len(), 2);
}

#[tokio::test]
async fn at10_child_without_final_text_yields_placeholder() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "",
        vec![("c1", "subagent", sub_new("reviewer", "say nothing"))],
    );
    gw.push_text("");
    gw.push_text("root noticed the empty reply");
    let (o, sid) = root_with_reviewer(&env, &gw, &["subagent"], &[], vec![]).await;

    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Completed);
    let tools = tool_texts(&history(&o, &sid).await);
    assert!(tools[0].contains(PLACEHOLDER), "{}", tools[0]);
    let mut c = env.sql().await;
    let result_json: String =
        sqlx::query("SELECT result_json FROM tool_invocations WHERE tool_name = 'subagent'")
            .fetch_one(&mut c)
            .await
            .unwrap()
            .get(0);
    let v: Value = serde_json::from_str(&result_json).unwrap();
    assert_eq!(v["metadata"]["empty_text"], json!(true));
    assert_eq!(v["metadata"]["status"], json!("completed"));
}

#[tokio::test]
async fn at13_fake_proves_routing_selection_follows_the_child_definition() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "",
        vec![("c1", "subagent", sub_new("reviewer", "route me"))],
    );
    gw.push_text("child text");
    gw.push_text("root done");
    let (o, sid) = root_with_reviewer(&env, &gw, &["subagent"], &[], vec![]).await;
    run_turn(&o, &sid, "go").await;

    let reqs = gw.requests();
    assert_eq!(
        (reqs[0].provider_id.as_str(), reqs[0].model_id.as_str()),
        ("fake", "model-x")
    );
    assert_eq!(
        (reqs[1].provider_id.as_str(), reqs[1].model_id.as_str()),
        ("fake", "model-y")
    );
    assert_eq!(
        (reqs[2].provider_id.as_str(), reqs[2].model_id.as_str()),
        ("fake", "model-x")
    );
    // Routing + fingerprint của attempt được persist theo từng run.
    let child = links(&env, &sid).await[0].child_session_id.clone().unwrap();
    let mut c = env.sql().await;
    let row = sqlx::query("SELECT provider_id, model_id, provider_config_fingerprint FROM agent_runs WHERE session_id = ?1")
        .bind(&child)
        .fetch_one(&mut c)
        .await
        .unwrap();
    assert_eq!(row.get::<String, _>(0), "fake");
    assert_eq!(row.get::<String, _>(1), "model-y");
    assert_eq!(row.get::<Option<String>, _>(2).as_deref(), Some("scripted"));
}

#[tokio::test]
async fn at14_no_second_run_can_enter_an_active_child_and_history_stays_clean() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (slow, slow_runs) = Probe::new(
        "slow_ro",
        ToolEffect::ReadOnly,
        Behavior::Sleep(Duration::from_millis(900)),
    );
    gw.push_tool_calls("", vec![("c1", "subagent", sub_new("reviewer", "work"))]);
    gw.push_tool_calls("", vec![("k1", "slow_ro", json!({"text": "t"}))]);
    gw.push_text("child final");
    gw.push_text("root done");
    let (o, sid) = root_with_reviewer(&env, &gw, &["subagent"], &["slow_ro"], vec![slow]).await;

    let turn = o.sessions().submit(&alice(), &sid, "go").await.unwrap();
    // Chờ child đang chạy (tool chậm) rồi cố submit trực tiếp vào child session: bị từ chối
    // (child chỉ nhận input qua parent). Tranh chấp giữa hai parent invocation được chứng minh
    // ở store (`concurrent_resumes_of_one_child_admit_exactly_one`).
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while slow_runs.load(Ordering::SeqCst) == 0 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "child never ran its tool"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let child = links(&env, &sid).await[0].child_session_id.clone().unwrap();
    let e = o
        .sessions()
        .submit(&alice(), &child, "intruder")
        .await
        .unwrap_err();
    assert_eq!(e.code(), ErrorCode::PermissionDenied);

    let r = wait_terminal(&o, &alice(), &sid, &turn.turn_id).await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    let ch = history(&o, &child).await;
    assert_eq!(ch.len(), 4, "user, assistant(call), tool, final: {ch:?}");
    assert!(ch.iter().all(|m| m.text != "intruder"));
    let seqs: Vec<u64> = ch.iter().map(|m| m.sequence).collect();
    assert_eq!(seqs, [1, 2, 3, 4]);
}

#[tokio::test]
async fn at16_history_and_child_link_survive_restart() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "",
        vec![("c1", "subagent", sub_new("reviewer", "persist me"))],
    );
    gw.push_text("persisted answer");
    gw.push_text("root done");
    let (o, sid) = root_with_reviewer(&env, &gw, &["subagent"], &[], vec![]).await;
    run_turn(&o, &sid, "go").await;
    let l = links(&env, &sid).await;
    let (child, turn) = (
        l[0].child_session_id.clone().unwrap(),
        l[0].child_turn_id.clone().unwrap(),
    );
    o.shutdown().await.unwrap();

    let gw2 = ScriptedGateway::new();
    let cfg = env.config(vec![env.root(&["subagent"], &[]), env.reviewer(&[], &[])]);
    let o2 = build(cfg, &gw2, vec![]).await;
    let l2 = links(&env, &sid).await;
    assert_eq!(l2[0].child_session_id.as_deref(), Some(child.as_str()));
    assert_eq!(l2[0].child_turn_id.as_deref(), Some(turn.as_str()));
    let ch = history(&o2, &child).await;
    assert_eq!(
        ch.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(),
        ["persist me", "persisted answer"]
    );
    let cr = o2.sessions().result(&alice(), &child, &turn).await.unwrap();
    assert_eq!(cr.output.as_deref(), Some("persisted answer"));
    let rh = history(&o2, &sid).await;
    assert!(tool_texts(&rh)[0].contains(&format!("sessionID=\"{child}\"")));
    assert_eq!(gw2.call_count(), 0, "reopen must not call any model");
}

#[tokio::test]
async fn at38_lost_triggers_after_admission_still_run_exactly_one_child_turn() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("c1", "subagent", sub_new("reviewer", "once"))]);
    gw.push_text("child once");
    gw.push_text("root done");
    let cfg = env.config(vec![env.root(&["subagent"], &[]), env.reviewer(&[], &[])]);
    // Mọi trigger sau admission (root và child) bị bỏ: claim đã commit nhưng chưa spawn.
    let o = build_with(cfg, &gw, vec![]).await.unwrap();
    o.set_drop_admission_triggers(true);
    let sid = o.sessions().create(&alice(), "root").await.unwrap();

    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    let child = links(&env, &sid).await[0].child_session_id.clone().unwrap();
    assert_eq!(
        scalar_i64(
            &env,
            "SELECT COUNT(*) FROM agent_runs WHERE session_id = ?1",
            &child
        )
        .await,
        1
    );
    assert_eq!(gw.call_count(), 3);
    assert!(tool_texts(&history(&o, &sid).await)[0].contains("child once"));
}

#[tokio::test]
async fn at38_child_terminal_before_parent_result_commit_is_never_readmitted() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("c1", "subagent", sub_new("reviewer", "do once"))]);
    gw.push_text("child final");
    gw.push_text("never reached");
    let (o, sid) = root_with_reviewer(&env, &gw, &["subagent"], &[], vec![]).await;
    // Fault: parent không commit được tool result (child đã terminal trước đó).
    let mut c = env.sql().await;
    sqlx::query(
        "CREATE TRIGGER block_root_tool_msg BEFORE INSERT ON messages \
         WHEN NEW.role = 'tool' AND NEW.session_id IN \
              (SELECT id FROM sessions WHERE parent_session_id IS NULL) \
         BEGIN SELECT RAISE(ABORT, 'blocked'); END",
    )
    .execute(&mut c)
    .await
    .unwrap();

    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Interrupted);
    assert_eq!(
        r.error.as_ref().map(|e| e.code.as_str()),
        Some("TOOL_OUTCOME_UNKNOWN")
    );
    // Vài chu kỳ sweep: không admit lại, không gọi model lần nữa.
    tokio::time::sleep(Duration::from_millis(400)).await;
    let l = links(&env, &sid).await;
    let (child, turn) = (
        l[0].child_session_id.clone().unwrap(),
        l[0].child_turn_id.clone().unwrap(),
    );
    assert_eq!(
        scalar_i64(
            &env,
            "SELECT COUNT(*) FROM agent_runs WHERE session_id = ?1",
            &child
        )
        .await,
        1
    );
    assert_eq!(gw.call_count(), 2);
    // Child final vẫn đọc được qua link đã persist.
    let cr = o.sessions().result(&alice(), &child, &turn).await.unwrap();
    assert_eq!(cr.status, RunStatus::Completed);
    assert_eq!(cr.output.as_deref(), Some("child final"));
}

#[tokio::test]
async fn at38_failed_child_admission_leaves_no_trace_and_parent_gets_a_tool_error() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("c1", "subagent", sub_new("reviewer", "x"))]);
    gw.push_text("root saw the failure");
    let (o, sid) = root_with_reviewer(&env, &gw, &["subagent"], &[], vec![]).await;
    let mut c = env.sql().await;
    sqlx::query(
        "CREATE TRIGGER fail_child_run BEFORE INSERT ON agent_runs \
         WHEN NEW.session_id IN (SELECT id FROM sessions WHERE parent_session_id IS NOT NULL) \
         BEGIN SELECT RAISE(ABORT, 'injected'); END",
    )
    .execute(&mut c)
    .await
    .unwrap();

    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert!(tool_texts(&history(&o, &sid).await)[0].contains("CHILD_FAILED"));
    let n: i64 = sqlx::query("SELECT COUNT(*) FROM sessions WHERE parent_session_id IS NOT NULL")
        .fetch_one(&mut c)
        .await
        .unwrap()
        .get(0);
    assert_eq!(n, 0, "atomic: no half-created child");
    let l = links(&env, &sid).await;
    assert!(l[0].child_session_id.is_none() && l[0].child_turn_id.is_none());
    assert_eq!(gw.call_count(), 2, "child never ran");
}
