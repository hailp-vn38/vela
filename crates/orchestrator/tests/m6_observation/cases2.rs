use super::observer::*;
use super::support::*;

#[tokio::test]
async fn at25_dropping_the_subscription_does_not_cancel_the_run() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_delayed(
        Duration::from_millis(300),
        ModelResponse {
            text: "finished anyway".into(),
            finish_reason: "end_turn".into(),
            tool_calls: vec![],
            usage: None,
        },
    );
    let (o, sid) = single(&env, &gw, None).await;
    let mut sub = o.subscribe(&alice(), &sid).await.unwrap();
    let turn = o.sessions().submit(&alice(), &sid, "go").await.unwrap();
    // 202 đã trả (submit xong) trong khi run còn chạy.
    assert_eq!(
        o.sessions()
            .result(&alice(), &sid, &turn.turn_id)
            .await
            .unwrap()
            .status,
        RunStatus::Running
    );
    let first = sub.recv().await;
    assert!(matches!(first, Some(FeedItem::Event(_))));
    drop(sub); // client disconnect

    assert_eq!(
        wait_terminal(&o, &sid, &turn.turn_id).await,
        RunStatus::Completed
    );
    let r = o
        .sessions()
        .result(&alice(), &sid, &turn.turn_id)
        .await
        .unwrap();
    assert_eq!(r.output.as_deref(), Some("finished anyway"));
}

// ───────────────────────────── AT-29 / ST-04 / AT-31 ─────────────────────────────

#[tokio::test]
async fn at29_st04_child_events_reach_the_family_before_the_parent_tool_completes() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_response(call(
        "c1",
        "subagent",
        json!({ "agent": "reviewer", "description": "d", "prompt": "review" }),
    ));
    gw.push_delayed(
        Duration::from_millis(300),
        ModelResponse {
            text: "child verdict".into(),
            finish_reason: "end_turn".into(),
            tool_calls: vec![],
            usage: None,
        },
    );
    gw.push_text("root done");
    let (o, sid) = family(&env, &gw, None).await;
    let col = collect(o.subscribe(&alice(), &sid).await.unwrap());
    let turn = o.sessions().submit(&alice(), &sid, "go").await.unwrap();

    // Child đang chạy: event của child đã lên family trong khi parent tool chưa completed.
    col.wait_for("child run.started", |e| {
        e.iter()
            .any(|x| x.event_type == "run.started" && x.session_id != sid)
    })
    .await;
    assert!(
        col.of("tool.completed").is_empty(),
        "parent tool chưa được completed khi child còn chạy"
    );
    assert_eq!(
        o.sessions()
            .result(&alice(), &sid, &turn.turn_id)
            .await
            .unwrap()
            .status,
        RunStatus::Running
    );
    assert_eq!(
        wait_terminal(&o, &sid, &turn.turn_id).await,
        RunStatus::Completed
    );
    col.wait_for("root run.completed", |e| {
        e.iter()
            .any(|x| x.event_type == "run.completed" && x.session_id == sid)
    })
    .await;
    // The parent wakes on the child's committed state, which can land before the child's own
    // terminal event is published, so wait for it instead of assuming it is already there.
    col.wait_for("child run.completed", |e| {
        e.iter()
            .any(|x| x.event_type == "run.completed" && x.session_id != sid)
    })
    .await;

    let events = col.events();
    assert!(events.iter().all(|e| e.root_session_id == sid));
    let child = events
        .iter()
        .find(|e| e.event_type == "run.started" && e.session_id != sid)
        .unwrap()
        .session_id
        .clone();
    let parent_started = position(&events, |e| {
        e.event_type == "tool.started" && e.session_id == sid
    });
    let changed = position(&events, |e| {
        e.event_type == "session.changed"
            && e.session_id == sid
            && e.payload["reason"] == json!("child_created")
    });
    assert_eq!(events[changed].payload["reason"], json!("child_created"));
    assert_eq!(events[changed].payload["child_session_id"], json!(child));
    assert!(events[changed].state_revision.is_some());
    let child_start = position(&events, |e| {
        e.event_type == "run.started" && e.session_id == child
    });
    let child_done = position(&events, |e| {
        e.event_type == "run.completed" && e.session_id == child
    });
    let parent_done = position(&events, |e| {
        e.event_type == "tool.completed" && e.session_id == sid
    });
    assert!(parent_started < changed && changed < child_start);
    // `child_done` vs `parent_done` is not ordered: the parent may read the committed terminal
    // state before the child's emitter publishes `run.completed`.
    assert!(child_start < child_done && child_start < parent_done);

    // Snapshot family: child được khám phá, có parent link và trạng thái terminal.
    let snap = o.snapshot(&alice(), &sid).await.unwrap();
    assert_eq!(snap.children.len(), 1);
    assert_eq!(snap.children[0].session_id, child);
    assert_eq!(
        snap.children[0].parent_session_id.as_deref(),
        Some(sid.as_str())
    );
    assert_eq!(
        snap.children[0].latest_run.as_ref().unwrap().status,
        RunStatus::Completed
    );
    assert_eq!(
        snap.root.invocations[0].child_session_id.as_deref(),
        Some(child.as_str())
    );
    assert!(!snap.has_active_work());
}

// ───────────────────────────── AT-30 / ST-06 ─────────────────────────────

#[tokio::test]
async fn at30_st06_a_lagged_reader_resyncs_alone_and_the_runtime_is_not_blocked() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let mut cfg = env.config(vec![env.root(&[])]);
    cfg.runtime.event_capacity = 32;
    let o = build(cfg, &gw, vec![], None).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();

    let mut slow = o.subscribe(&alice(), &sid).await.unwrap();
    let fast = collect(o.subscribe(&alice(), &sid).await.unwrap());
    for turn in 0..6 {
        let frag = "x".repeat(30);
        gw.push_stream_text(&[frag.as_str(); 10]);
        assert_eq!(
            run_turn(&o, &sid, &format!("turn {turn}")).await,
            RunStatus::Completed,
            "runtime không bị reader chậm chặn"
        );
        tokio::time::sleep(Duration::from_millis(30)).await; // fast reader drain
    }
    fast.wait_for("6 completions", |e| {
        e.iter().filter(|x| x.event_type == "run.completed").count() == 6
    })
    .await;
    assert!(
        !fast
            .items
            .lock()
            .unwrap()
            .iter()
            .any(|i| matches!(i, FeedItem::ResyncRequired)),
        "reader nhanh không bị ảnh hưởng"
    );

    // Reader chậm: bị resync rồi đóng riêng.
    assert_eq!(slow.recv().await, Some(FeedItem::ResyncRequired));
    assert_eq!(slow.recv().await, None);
    // Subscribe lại → vẫn nhận event bình thường.
    let mut again = o.subscribe(&alice(), &sid).await.unwrap();
    gw.push_text("after resync");
    let turn = o.sessions().submit(&alice(), &sid, "again").await.unwrap();
    assert!(matches!(again.recv().await, Some(FeedItem::Event(_))));
    assert_eq!(
        wait_terminal(&o, &sid, &turn.turn_id).await,
        RunStatus::Completed
    );
}

// ───────────────────────────── AT-32 / ST-09 / ST-11 ─────────────────────────────

#[tokio::test]
async fn at32_st09_other_owners_and_child_ids_are_denied_and_families_are_isolated() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_response(call(
        "c1",
        "subagent",
        json!({ "agent": "reviewer", "description": "d", "prompt": "review" }),
    ));
    gw.push_text("child");
    gw.push_text("root");
    let (o, sid) = family(&env, &gw, None).await;
    let bob = CallerContext::new("bob", "ws1");
    let other_ws = CallerContext::new("alice", "ws2");

    for stranger in [&bob, &other_ws] {
        let e = o.subscribe(stranger, &sid).await.unwrap_err();
        assert_eq!(e.code(), ErrorCode::PermissionDenied);
        let e = o.snapshot(stranger, &sid).await.unwrap_err();
        assert_eq!(e.code(), ErrorCode::PermissionDenied);
    }
    assert_eq!(
        o.subscribe(&alice(), "nope").await.unwrap_err().code(),
        ErrorCode::NotFound
    );

    // Family khác của cùng owner không rò event sang subscriber này.
    let other = o.sessions().create(&alice(), "root").await.unwrap();
    let mut spy = o.subscribe(&alice(), &other).await.unwrap();
    assert_eq!(run_turn(&o, &sid, "go").await, RunStatus::Completed);

    // Child do chính family này tạo: nằm trong snapshot, nhưng không thể subscribe/snapshot
    // trực tiếp theo child id và người lạ không thấy gì dù biết child id.
    let snap = o.snapshot(&alice(), &sid).await.unwrap();
    let child = snap.children[0].session_id.clone();
    assert_eq!(
        o.subscribe(&alice(), &child).await.unwrap_err().code(),
        ErrorCode::InvalidInput
    );
    assert_eq!(
        o.snapshot(&alice(), &child).await.unwrap_err().code(),
        ErrorCode::InvalidInput
    );
    assert_eq!(
        o.subscribe(&bob, &child).await.unwrap_err().code(),
        ErrorCode::PermissionDenied
    );
    assert_eq!(
        o.snapshot(&bob, &child).await.unwrap_err().code(),
        ErrorCode::PermissionDenied
    );
    let leaked = tokio::time::timeout(Duration::from_millis(150), spy.recv()).await;
    assert!(leaked.is_err(), "family khác không nhận event: {leaked:?}");
}

// ───────────────────────────── AT-33 / ST-07 ─────────────────────────────
