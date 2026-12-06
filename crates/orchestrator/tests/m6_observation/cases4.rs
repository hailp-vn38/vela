use super::observer::*;
use super::support::*;

#[tokio::test]
async fn at37_st15_out_of_order_publication_never_loses_or_regresses_canonical_state() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    child_family_script(&gw);
    let fault = FeedFault::new();
    fault.reverse_pairs(true);
    let (o, sid) = family(&env, &gw, Some(fault.clone())).await;
    // Refresh ngắn: event lẻ cuối bị giữ lại bởi fault, snapshot định kỳ bù phần đó.
    let obs = spawn_observer(o.clone(), sid.clone(), Duration::from_millis(150));
    obs.eventually("first snapshot", Duration::from_secs(5), |v| {
        v.snapshot.is_some()
    })
    .await;

    o.sessions().submit(&alice(), &sid, "go").await.unwrap();
    obs.eventually("converged", Duration::from_secs(15), |v| {
        root_completed(v) && v.snapshot.as_ref().is_some_and(|s| {
            s.children.len() == 1
                && matches!(&s.children[0].latest_run, Some(r) if r.status == RunStatus::Completed)
        })
    })
    .await;
    let v = obs.view.lock().unwrap();
    assert!(v.inversions > 0, "fault phải thật sự đảo thứ tự publish");
    assert_eq!(v.regressions, 0, "snapshot không bao giờ lùi revision");
    assert_eq!(v.subscriptions, 1, "không cần reconnect");
}

#[tokio::test]
async fn at45_st16_periodic_snapshot_converges_when_terminal_publication_is_lost() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_response(call("c1", "probe", probe_args()));
    gw.push_text("done");
    let (probe, _) = Probe::new("probe", ToolEffect::ReadOnly, Behavior::Echo);
    let fault = FeedFault::new();
    fault.suppress_terminal(true);
    let o = build(
        env.config(vec![env.root(&["probe"])]),
        &gw,
        vec![probe],
        Some(fault),
    )
    .await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();

    // Đối chứng: không refresh định kỳ → view kẹt ở trạng thái active dù SSE còn sống.
    let stuck = spawn_observer(o.clone(), sid.clone(), Duration::from_secs(3600));
    stuck
        .eventually("first snapshot", Duration::from_secs(5), |v| {
            v.snapshot.is_some()
        })
        .await;
    // Có refresh định kỳ ngắn → hội tụ mà không reconnect.
    let periodic = spawn_observer(o.clone(), sid.clone(), Duration::from_millis(100));
    periodic
        .eventually("first snapshot", Duration::from_secs(5), |v| {
            v.snapshot.is_some()
        })
        .await;

    let turn = o.sessions().submit(&alice(), &sid, "go").await.unwrap();
    assert_eq!(
        wait_terminal(&o, &sid, &turn.turn_id).await,
        RunStatus::Completed
    );

    periodic
        .eventually(
            "periodic convergence",
            Duration::from_secs(5),
            root_completed,
        )
        .await;
    {
        let v = periodic.view.lock().unwrap();
        assert_eq!(v.terminal_events, 0, "terminal publication thật sự bị mất");
        assert_eq!(v.subscriptions, 1, "connection vẫn sống, không reconnect");
        assert_eq!(v.resyncs, 0);
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        !root_completed(&stuck.view.lock().unwrap()),
        "không có refresh định kỳ thì invalidation đã mất không tự hội tụ"
    );
}

// ───────────────────────────── lifecycle / config ─────────────────────────────

#[tokio::test]
async fn shutdown_ends_subscriptions_and_rejects_new_observation() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (o, sid) = single(&env, &gw, None).await;
    let mut sub = o.subscribe(&alice(), &sid).await.unwrap();
    o.shutdown().await.unwrap();
    assert_eq!(sub.recv().await, None);
    assert_eq!(
        o.subscribe(&alice(), &sid).await.unwrap_err().code(),
        ErrorCode::ShuttingDown
    );
    assert_eq!(
        o.snapshot(&alice(), &sid).await.unwrap_err().code(),
        ErrorCode::ShuttingDown
    );
}

#[tokio::test]
async fn archiving_and_cancelling_publish_committed_invalidations() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.hold();
    let (o, sid) = single(&env, &gw, None).await;
    let col = collect(o.subscribe(&alice(), &sid).await.unwrap());
    let turn = o.sessions().submit(&alice(), &sid, "go").await.unwrap();
    col.wait_for("run.started", |e| {
        e.iter().any(|x| x.event_type == "run.started")
    })
    .await;
    o.sessions().cancel(&alice(), &sid).await.unwrap();
    assert_eq!(
        wait_terminal(&o, &sid, &turn.turn_id).await,
        RunStatus::Cancelled
    );
    col.wait_for("run.cancelled", |e| {
        e.iter().any(|x| x.event_type == "run.cancelled")
    })
    .await;
    o.sessions().archive(&alice(), &sid).await.unwrap();
    col.wait_for("archived", |e| {
        e.iter()
            .any(|x| x.event_type == "session.changed" && x.payload["reason"] == json!("archived"))
    })
    .await;
    let events = col.events();
    let revs: Vec<i64> = events.iter().filter_map(|e| e.state_revision).collect();
    assert!(revs.windows(2).all(|w| w[0] <= w[1]), "{revs:?}");
    assert!(o.snapshot(&alice(), &sid).await.unwrap().root.archived);
}

#[tokio::test]
async fn invalid_observation_limits_are_rejected_at_build() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    for edit in [
        (|c: &mut OrchestratorConfig| c.runtime.event_capacity = 1) as fn(&mut OrchestratorConfig),
        |c| c.runtime.event_capacity = 1_000_000,
        |c| c.runtime.event_delta_max_bytes = 8,
        |c| c.runtime.snapshot_refresh = Duration::ZERO,
    ] {
        let mut setup = env.config(vec![env.root(&[])]);
        edit(&mut setup.cfg);
        let err = Orchestrator::builder(setup.cfg)
            .gateway(gw.clone())
            .agents(setup.agents)
            .build()
            .await
            .err()
            .expect("config must be rejected");
        assert_eq!(err.reason(), Some(ConfigReason::InvalidRuntimeConfig));
    }
    let o = build(env.config(vec![env.root(&[])]), &gw, vec![], None).await;
    assert_eq!(o.snapshot_refresh_interval(), Duration::from_secs(30));
}

#[tokio::test]
async fn large_text_fragments_are_split_without_losing_order_or_text() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let big = "é".repeat(500); // 1000 byte
    gw.push_stream_text(&[big.as_str(), "tail"]);
    let mut cfg = env.config(vec![env.root(&[])]);
    cfg.runtime.event_delta_max_bytes = 64;
    let o = build(cfg, &gw, vec![], None).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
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
    assert!(deltas.len() > 2);
    assert!(deltas
        .iter()
        .all(|e| e.payload["delta"].as_str().unwrap().len() <= 64));
    for (i, e) in deltas.iter().enumerate() {
        assert_eq!(e.payload["delta_index"], json!(i));
    }
    assert_eq!(deltas_of(&events, &sid), format!("{big}tail"));
}

#[tokio::test]
async fn at27_st02_tool_runs_only_after_the_response_finished_and_calls_are_persisted() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    // Gateway báo call đã ghép đủ (arguments từng mảnh đã được assemble) trước `Finished`.
    gw.push_response_streamed(
        vec![StreamEvent::ToolCallReady {
            id: "c1".into(),
            name: "probe".into(),
        }],
        call("c1", "probe", probe_args()),
    );
    gw.push_text("done");
    let (probe, runs) = Probe::new("probe", ToolEffect::Mutating, Behavior::Echo);
    let (o, sid) = single(&env, &gw, Some(probe)).await;
    let col = collect(o.subscribe(&alice(), &sid).await.unwrap());
    assert_eq!(run_turn(&o, &sid, "go").await, RunStatus::Completed);
    col.wait_for("run.completed", |e| {
        e.iter().any(|x| x.event_type == "run.completed")
    })
    .await;
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    let events = col.events();
    let ended = position(&events, |e| e.event_type == "step.ended");
    let committed = position(&events, |e| e.event_type == "message.committed");
    let started = position(&events, |e| e.event_type == "tool.started");
    let done = position(&events, |e| e.event_type == "tool.completed");
    // Finished → persist assistant+invocation → mới dispatch tool.
    assert!(ended < committed && committed <= started && started < done);
}

#[tokio::test]
async fn message_committed_includes_message_id_and_text_for_tool_call_and_final_steps() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "I will call probe now",
        vec![("c1", "probe", probe_args())],
    );
    gw.push_text("Completed probe now");
    let (probe, _) = Probe::new("probe", ToolEffect::ReadOnly, Behavior::Echo);
    let (o, sid) = single(&env, &gw, Some(probe)).await;
    let col = collect(o.subscribe(&alice(), &sid).await.unwrap());

    assert_eq!(run_turn(&o, &sid, "go").await, RunStatus::Completed);
    col.wait_for("run.completed", |e| {
        e.iter().any(|x| x.event_type == "run.completed")
    })
    .await;

    let committed = col.of("message.committed");
    assert_eq!(committed.len(), 2);

    let first = &committed[0];
    assert_eq!(first.payload["role"], json!("assistant"));
    assert_eq!(first.payload["final"], json!(false));
    assert!(
        first.payload["message_id"]
            .as_str()
            .is_some_and(|id| !id.is_empty()),
        "tool-call message.committed must include message_id"
    );
    assert_eq!(
        first.payload["text"],
        json!("I will call probe now")
    );
    assert_eq!(first.payload["tool_call_count"], json!(1));

    let second = &committed[1];
    assert_eq!(second.payload["role"], json!("assistant"));
    assert_eq!(second.payload["final"], json!(true));
    assert!(
        second.payload["message_id"]
            .as_str()
            .is_some_and(|id| !id.is_empty()),
        "final message.committed must include message_id"
    );
    assert_eq!(
        second.payload["text"],
        json!("Completed probe now")
    );

    let snap = o.snapshot(&alice(), &sid).await.unwrap();
    let assistant_msgs: Vec<_> = snap
        .root
        .recent_messages
        .iter()
        .filter(|m| m.role == MessageRole::Assistant)
        .collect();
    assert_eq!(assistant_msgs.len(), 2);
    assert_eq!(
        first.payload["message_id"].as_str(),
        Some(assistant_msgs[0].id.as_str())
    );
    assert_eq!(
        second.payload["message_id"].as_str(),
        Some(assistant_msgs[1].id.as_str())
    );
}
