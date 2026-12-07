use super::observer::*;
use super::support::*;

#[tokio::test]
async fn at33_st07_failed_tool_result_commit_publishes_no_confirmed_completion() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_response(call("c1", "probe", probe_args()));
    gw.push_text("never reached");
    let (probe, runs) = Probe::new("probe", ToolEffect::Mutating, Behavior::Echo);
    let (o, sid) = single(&env, &gw, Some(probe)).await;
    let mut c = env.sql().await;
    sqlx::query(
        "CREATE TRIGGER block_tool_msg BEFORE INSERT ON messages WHEN NEW.role = 'tool' \
         BEGIN SELECT RAISE(ABORT, 'injected'); END",
    )
    .execute(&mut c)
    .await
    .unwrap();
    let col = collect(o.subscribe(&alice(), &sid).await.unwrap());

    assert_eq!(run_turn(&o, &sid, "go").await, RunStatus::Interrupted);
    col.wait_for("run.interrupted", |e| {
        e.iter().any(|x| x.event_type == "run.interrupted")
    })
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await; // vài chu kỳ sweep

    let types = col.types();
    assert!(
        !types
            .iter()
            .any(|t| t == "tool.completed" || t == "run.completed"),
        "không có completion giả: {types:?}"
    );
    assert_eq!(runs.load(Ordering::SeqCst), 1, "không replay");
    let interrupted = col.of("tool.interrupted");
    assert_eq!(interrupted.len(), 1);
    assert_eq!(
        interrupted[0].payload["error_code"],
        json!("TOOL_OUTCOME_UNKNOWN")
    );
    let snap = o.snapshot(&alice(), &sid).await.unwrap();
    assert_eq!(
        snap.root.invocations[0].status,
        InvocationStatus::Interrupted
    );
}

#[tokio::test]
async fn at33_failed_final_commit_publishes_run_failed_not_run_completed() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_text("final text");
    let (o, sid) = single(&env, &gw, None).await;
    let mut c = env.sql().await;
    sqlx::query(
        "CREATE TRIGGER block_complete BEFORE UPDATE ON agent_runs WHEN NEW.status = 'completed' \
         BEGIN SELECT RAISE(ABORT, 'injected'); END",
    )
    .execute(&mut c)
    .await
    .unwrap();
    let col = collect(o.subscribe(&alice(), &sid).await.unwrap());

    assert_eq!(run_turn(&o, &sid, "go").await, RunStatus::Failed);
    col.wait_for("run.failed", |e| {
        e.iter().any(|x| x.event_type == "run.failed")
    })
    .await;
    let types = col.types();
    assert!(!types.iter().any(|t| t == "run.completed"), "{types:?}");
    assert!(
        col.of("message.committed").is_empty(),
        "final message không commit nên không được báo committed"
    );
}

// ───────────────────────────── AT-34 / ST-08 ─────────────────────────────

#[tokio::test]
async fn at34_st08_unknown_mutating_outcome_is_visible_as_interrupted_and_never_replayed() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_response(call("c1", "probe", probe_args()));
    gw.push_text("never");
    let (probe, runs) = Probe::new(
        "probe",
        ToolEffect::Mutating,
        Behavior::Sleep(Duration::from_secs(5)),
    );
    let mut cfg = env.config(vec![env.root(&["probe"])]);
    cfg.runtime.tool_timeout = Duration::from_millis(100);
    let o = build(cfg.clone(), &gw, vec![probe.clone()], None).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let col = collect(o.subscribe(&alice(), &sid).await.unwrap());

    assert_eq!(run_turn(&o, &sid, "go").await, RunStatus::Interrupted);
    col.wait_for("run.interrupted", |e| {
        e.iter().any(|x| x.event_type == "run.interrupted")
    })
    .await;
    let types = col.types();
    assert!(
        !types
            .iter()
            .any(|t| t == "tool.failed" || t == "tool.completed"),
        "{types:?}"
    );
    let tool_pos = types.iter().position(|t| t == "tool.interrupted").unwrap();
    let run_pos = types.iter().position(|t| t == "run.interrupted").unwrap();
    assert!(tool_pos < run_pos);

    // Snapshot hiển thị unresolved, kể cả sau restart (recovery bị chặn, không replay).
    o.shutdown().await.unwrap();
    drop(o);
    let gw2 = ScriptedGateway::new();
    let o2 = build(cfg, &gw2, vec![probe], None).await;
    let snap = o2.snapshot(&alice(), &sid).await.unwrap();
    let run = snap.root.latest_run.as_ref().unwrap();
    assert_eq!(run.status, RunStatus::Interrupted);
    assert_eq!(
        snap.root.invocations[0].status,
        InvocationStatus::Interrupted
    );
    assert!(!snap.has_active_work());
    assert_eq!(runs.load(Ordering::SeqCst), 1, "không replay sau restart");
}

// ───────────────────────────── snapshot ─────────────────────────────

#[tokio::test]
async fn snapshot_is_canonical_bounded_and_tracks_revisions() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let mut cfg = env.config(vec![env.root(&[])]);
    cfg.runtime.page_size = 3;
    let o = build(cfg, &gw, vec![], None).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();

    let empty = o.snapshot(&alice(), &sid).await.unwrap();
    assert!(empty.root.latest_run.is_none() && empty.children.is_empty());
    assert!(!empty.has_active_work());

    let mut last = empty.root.state_revision;
    for i in 0..3 {
        assert_eq!(
            run_turn(&o, &sid, &format!("m{i}")).await,
            RunStatus::Completed
        );
        let snap = o.snapshot(&alice(), &sid).await.unwrap();
        assert!(
            snap.root.state_revision > last,
            "revision tăng theo transaction"
        );
        last = snap.root.state_revision;
    }
    let snap = o.snapshot(&alice(), &sid).await.unwrap();
    // 6 message canonical nhưng snapshot chỉ mang 3 gần nhất, đúng thứ tự.
    assert_eq!(snap.root.recent_messages.len(), 3);
    let seq: Vec<u64> = snap
        .root
        .recent_messages
        .iter()
        .map(|m| m.sequence)
        .collect();
    assert!(seq.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(snap.root.recent_messages[2].text, "echo: m2");
    // Lịch sử đầy đủ vẫn đọc bằng phân trang.
    let all = o
        .sessions()
        .history(&alice(), &sid, PageRequest::first(100))
        .await
        .unwrap();
    assert!(all.items.len() == 3 || all.next_cursor.is_some());
}

#[tokio::test]
async fn snapshot_reports_active_work_while_running() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.hold();
    let (o, sid) = single(&env, &gw, None).await;
    let turn = o.sessions().submit(&alice(), &sid, "go").await.unwrap();
    let snap = o.snapshot(&alice(), &sid).await.unwrap();
    assert!(snap.has_active_work());
    assert_eq!(
        snap.root.latest_run.as_ref().unwrap().status,
        RunStatus::Running
    );
    gw.release();
    wait_terminal(&o, &sid, &turn.turn_id).await;
    assert!(!o.snapshot(&alice(), &sid).await.unwrap().has_active_work());
}

// ───────────────────── AT-31 / ST-10 / AT-37 / ST-15 / AT-45 / ST-16 ─────────────────────

#[tokio::test]
async fn at31_st05_st10_client_converges_across_child_creation_and_reconnect() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    child_family_script(&gw);
    let (o, sid) = family(&env, &gw, None).await;
    let obs = spawn_observer(o.clone(), sid.clone(), Duration::from_secs(30));
    obs.eventually("first snapshot", Duration::from_secs(5), |v| {
        v.snapshot.is_some()
    })
    .await;

    let turn = o.sessions().submit(&alice(), &sid, "go").await.unwrap();
    obs.eventually("child discovered", Duration::from_secs(10), |v| {
        v.snapshot.as_ref().is_some_and(|s| s.children.len() == 1)
    })
    .await;
    // Không refresh định kỳ (30s): hội tụ hoàn toàn nhờ invalidation từ committed events.
    obs.eventually("converged", Duration::from_secs(10), |v| {
        root_completed(v)
            && v.snapshot.as_ref().is_some_and(|s| {
                matches!(&s.children[0].latest_run, Some(r) if r.status == RunStatus::Completed)
            })
    })
    .await;
    wait_terminal(&o, &sid, &turn.turn_id).await;
    let v = obs.view.lock().unwrap();
    assert_eq!(v.regressions, 0, "state không regress");
    assert_eq!(v.subscriptions, 1);
    assert!(v.previews.is_empty(), "canonical terminal thay preview");
}

#[tokio::test]
async fn st05_a_reconnecting_client_recovers_terminal_state_from_snapshot() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_delayed(
        Duration::from_millis(300),
        ModelResponse {
            text: "done while away".into(),
            finish_reason: "end_turn".into(),
            tool_calls: vec![],
            usage: None,
        },
    );
    let (o, sid) = single(&env, &gw, None).await;
    let turn = o.sessions().submit(&alice(), &sid, "go").await.unwrap();
    // Client 1 mở rồi mất kết nối giữa chừng.
    let sub = o.subscribe(&alice(), &sid).await.unwrap();
    drop(sub);
    assert_eq!(
        wait_terminal(&o, &sid, &turn.turn_id).await,
        RunStatus::Completed
    );
    // Client 2 kết nối sau khi run đã kết thúc: subscribe rồi snapshot thấy terminal state.
    let obs = spawn_observer(o.clone(), sid.clone(), Duration::from_secs(30));
    obs.eventually(
        "terminal from snapshot",
        Duration::from_secs(5),
        root_completed,
    )
    .await;
}
