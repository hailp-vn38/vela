use super::observer::*;
use super::support::*;

// ───────────────────────────── AT-26 / ST-01 / ST-12 ─────────────────────────────

#[tokio::test]
async fn at26_st01_text_deltas_arrive_in_order_and_only_the_final_message_is_stored() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let frags: Vec<String> = (0..20).map(|i| format!("p{i} ")).collect();
    let refs: Vec<&str> = frags.iter().map(String::as_str).collect();
    gw.push_stream_text(&refs);
    let (o, sid) = single(&env, &gw, None).await;
    let col = collect(o.subscribe(&alice(), &sid).await.unwrap());

    assert_eq!(run_turn(&o, &sid, "go").await, RunStatus::Completed);
    col.wait_for("run.completed", |e| {
        e.iter().any(|x| x.event_type == "run.completed")
    })
    .await;

    let events = col.events();
    let deltas: Vec<&ExecutionEvent> = events
        .iter()
        .filter(|e| e.event_type == "text.delta")
        .collect();
    // Có API key được cấu hình nên feed giữ lại phần đuôi để che secret bị cắt: số delta có
    // thể ít hơn số fragment, nhưng text ghép lại và thứ tự không đổi.
    assert!(
        deltas.len() >= 2,
        "text phải được stream, không dồn một lần"
    );
    let step_ids: std::collections::HashSet<_> = deltas
        .iter()
        .map(|e| e.payload["step_id"].as_str().unwrap())
        .collect();
    assert_eq!(step_ids.len(), 1, "một step");
    for (i, e) in deltas.iter().enumerate() {
        assert_eq!(e.payload["delta_index"], json!(i), "index đơn điệu");
        assert_eq!(e.state_revision, None, "delta là ephemeral");
    }
    assert_eq!(deltas_of(&events, &sid), frags.concat());
    let started = position(&events, |e| e.event_type == "step.started");
    let ended = position(&events, |e| e.event_type == "step.ended");
    let first = position(&events, |e| e.event_type == "text.delta");
    assert!(started < first && first < ended);
    assert_eq!(events[ended].payload["completed"], json!(true));

    // SQLite chỉ giữ message đã commit: 1 user + 1 assistant (không message theo delta).
    let h = o
        .sessions()
        .history(&alice(), &sid, PageRequest::first(100))
        .await
        .unwrap()
        .items;
    assert_eq!(h.len(), 2);
    assert_eq!(h[1].role, MessageRole::Assistant);
    assert_eq!(h[1].text, frags.concat());
    let mut c = env.sql().await;
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages")
        .fetch_one(&mut c)
        .await
        .unwrap();
    assert_eq!(n, 2);
}

#[tokio::test]
async fn st12_st13_stream_error_before_finished_runs_no_tool_and_marks_the_preview_incomplete() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_stream_failure(
        vec![
            StreamEvent::TextDelta("partial ".into()),
            StreamEvent::ToolCallReady {
                id: "c1".into(),
                name: "probe".into(),
            },
        ],
        GatewayError::InvalidRequest,
    );
    let (probe, runs) = Probe::new("probe", ToolEffect::Mutating, Behavior::Echo);
    let (o, sid) = single(&env, &gw, Some(probe)).await;
    let col = collect(o.subscribe(&alice(), &sid).await.unwrap());

    assert_eq!(run_turn(&o, &sid, "go").await, RunStatus::Failed);
    col.wait_for("run.failed", |e| {
        e.iter().any(|x| x.event_type == "run.failed")
    })
    .await;

    assert_eq!(runs.load(Ordering::SeqCst), 0, "ST-13: tool không được gọi");
    let events = col.events();
    assert!(
        events.iter().all(|e| e.event_type != "tool.started"),
        "không invocation nào được persist: {:?}",
        types_of(&events)
    );
    assert_eq!(deltas_of(&events, &sid), "partial ");
    let ended = events
        .iter()
        .find(|e| e.event_type == "step.ended")
        .unwrap();
    assert_eq!(ended.payload["completed"], json!(false));
    assert!(ended.payload["error_code"].is_string());
    // Delta không phải final text bền vững.
    let h = o
        .sessions()
        .history(&alice(), &sid, PageRequest::first(100))
        .await
        .unwrap()
        .items;
    assert!(h.iter().all(|m| m.role != MessageRole::Assistant));
    let snap = o.snapshot(&alice(), &sid).await.unwrap();
    assert!(snap.root.invocations.is_empty());
}

// ───────────────────────────── AT-28 / ST-03 / ST-14 ─────────────────────────────

#[tokio::test]
async fn at28_st03_progress_is_ephemeral_and_terminal_events_follow_the_commit() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_response(call("c1", "probe", probe_args()));
    gw.push_text("done");
    let (probe, _) = Probe::new(
        "probe",
        ToolEffect::ReadOnly,
        Behavior::Progress {
            n: 3,
            gap: Duration::from_millis(40),
        },
    );
    let (o, sid) = single(&env, &gw, Some(probe)).await;
    let mut sub = o.subscribe(&alice(), &sid).await.unwrap();
    let turn = o.sessions().submit(&alice(), &sid, "go").await.unwrap();

    let mut seen: Vec<ExecutionEvent> = Vec::new();
    loop {
        let Some(FeedItem::Event(e)) = tokio::time::timeout(Duration::from_secs(15), sub.recv())
            .await
            .expect("timeout")
        else {
            panic!("feed ended early");
        };
        // Mọi committed event phải thấy được trong snapshot ngay khi nhận (publish sau commit).
        if let Some(rev) = e.state_revision {
            let snap = o.snapshot(&alice(), &sid).await.unwrap();
            assert!(
                snap.covers(&e.session_id, rev),
                "{} rev {rev} chưa commit",
                e.event_type
            );
            if e.event_type == "tool.completed" {
                let inv = &snap.root.invocations[0];
                assert_eq!(inv.status, InvocationStatus::Completed);
            }
            if e.event_type == "run.completed" {
                let r = snap.root.latest_run.as_ref().unwrap();
                assert_eq!(r.status, RunStatus::Completed);
            }
        }
        let done = e.event_type == "run.completed";
        seen.push(e);
        if done {
            break;
        }
    }
    wait_terminal(&o, &sid, &turn.turn_id).await;

    let started = position(&seen, |e| e.event_type == "tool.started");
    let first_progress = position(&seen, |e| e.event_type == "tool.progress");
    let completed = position(&seen, |e| e.event_type == "tool.completed");
    assert!(started < first_progress && first_progress < completed);
    let progress: Vec<_> = seen
        .iter()
        .filter(|e| e.event_type == "tool.progress")
        .collect();
    assert_eq!(progress.len(), 3);
    assert!(progress.iter().all(|e| e.state_revision.is_none()));
    assert_eq!(progress[2].payload["message"], json!("step 2"));
    assert_eq!(progress[0].payload["tool_call_id"], json!("c1"));
    assert_eq!(seen[started].payload["tool_name"], json!("probe"));
    assert_eq!(seen[started].payload["arguments"], probe_args());
    assert_eq!(seen[completed].payload["arguments"], probe_args());
    assert_eq!(seen[completed].payload["output"], json!("probe:done"));
    assert_eq!(
        seen[completed].payload["result"]["content"],
        json!("probe:done")
    );
    assert_eq!(seen[started].root_session_id, sid);

    // Progress có thể mất: snapshot (canonical) không cần nó để dựng lại state.
    let snap = o.snapshot(&alice(), &sid).await.unwrap();
    assert_eq!(snap.root.invocations[0].status, InvocationStatus::Completed);
    assert_eq!(snap.root.invocations[0].arguments, probe_args());
    assert_eq!(
        snap.root.invocations[0].result.as_ref().unwrap()["content"],
        json!("probe:done")
    );
}

#[tokio::test]
async fn progress_bursts_are_throttled_and_never_block_the_tool() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_response(call("c1", "probe", probe_args()));
    gw.push_text("done");
    let (probe, _) = Probe::new("probe", ToolEffect::ReadOnly, Behavior::Burst(500));
    let mut cfg = env.config(vec![env.root(&["probe"])]);
    cfg.runtime.progress_min_interval = Duration::from_secs(60);
    let o = build(cfg, &gw, vec![probe], None).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let col = collect(o.subscribe(&alice(), &sid).await.unwrap());

    assert_eq!(run_turn(&o, &sid, "go").await, RunStatus::Completed);
    col.wait_for("run.completed", |e| {
        e.iter().any(|x| x.event_type == "run.completed")
    })
    .await;
    assert_eq!(col.of("tool.progress").len(), 1, "burst bị throttle");
}

#[tokio::test]
async fn st14_two_tool_calls_persist_first_then_dispatch_sequentially() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "",
        vec![("c1", "probe", probe_args()), ("c2", "probe", probe_args())],
    );
    gw.push_text("done");
    let (probe, runs) = Probe::new("probe", ToolEffect::ReadOnly, Behavior::Echo);
    let (o, sid) = single(&env, &gw, Some(probe)).await;
    let col = collect(o.subscribe(&alice(), &sid).await.unwrap());

    assert_eq!(run_turn(&o, &sid, "go").await, RunStatus::Completed);
    col.wait_for("run.completed", |e| {
        e.iter().any(|x| x.event_type == "run.completed")
    })
    .await;
    assert_eq!(runs.load(Ordering::SeqCst), 2);

    let events = col.events();
    let call_of = |e: &ExecutionEvent| e.payload["tool_call_id"].as_str().map(str::to_owned);
    let s1 = position(&events, |e| {
        e.event_type == "tool.started" && call_of(e).as_deref() == Some("c1")
    });
    let s2 = position(&events, |e| {
        e.event_type == "tool.started" && call_of(e).as_deref() == Some("c2")
    });
    let d1 = position(&events, |e| {
        e.event_type == "tool.completed" && call_of(e).as_deref() == Some("c1")
    });
    let d2 = position(&events, |e| {
        e.event_type == "tool.completed" && call_of(e).as_deref() == Some("c2")
    });
    // Both calls are persisted (one `message.committed`) before the first starts; each call is
    // announced when it starts, so they run one after the other.
    let committed = position(&events, |e| e.event_type == "message.committed");
    assert_eq!(events[committed].payload["tool_call_count"], json!(2));
    assert!(
        committed < s1 && s1 < d1 && d1 < s2 && s2 < d2,
        "persist cả hai trước, rồi tuần tự"
    );
    let second_step = events
        .iter()
        .enumerate()
        .filter(|(_, e)| e.event_type == "step.started")
        .nth(1)
        .unwrap()
        .0;
    assert!(second_step > d2, "step kế tiếp chỉ sau mọi outcome");
}

// ───────────────────────────── AT-25 ─────────────────────────────
