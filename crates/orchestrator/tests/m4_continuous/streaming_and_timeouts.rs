use super::step_caps_and_compaction::checkpoints;
use super::support::*;

/// AT-26: 20 fragment live đúng thứ tự; SQLite chỉ có message đã commit.
#[tokio::test]
async fn at26_twenty_fragments_stream_in_order_and_only_the_final_is_stored() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let fragments: Vec<String> = (0..20).map(|i| format!("<{i}>")).collect();
    let refs: Vec<&str> = fragments.iter().map(String::as_str).collect();
    gw.push_stream_text(&refs);
    let (o, sid) = root_session(&env, env.config(vec![env.root(&[])]), &gw, vec![]).await;

    let r = run_turn(&o, &sid, "stream please").await;
    assert_eq!(r.status, RunStatus::Completed);
    assert_eq!(r.output.as_deref(), Some(fragments.concat().as_str()));

    let emitted: Vec<String> = gw
        .emitted_events()
        .into_iter()
        .map(|e| match e {
            StreamEvent::TextDelta(t) => t,
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    assert_eq!(emitted, fragments);

    // Không persist từng delta: đúng 2 message (user + final).
    assert_eq!(env.scalar("SELECT COUNT(*) FROM messages").await, 2);
    let h = history(&o, &sid).await;
    assert_eq!(h[1].text, fragments.concat());
}

/// AT-35: ToolCallReady rồi lỗi trước Finished → không execute, không persist invocation
/// và text preview không trở thành message.
#[tokio::test]
async fn at35_tool_call_ready_then_stream_error_runs_nothing_and_persists_nothing() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (echo, runs, _) = Probe::new("echo", Behavior::Echo);
    gw.push_stream_failure(
        vec![
            StreamEvent::TextDelta("partial preview".into()),
            StreamEvent::ToolCallReady {
                id: "c1".into(),
                name: "echo".into(),
            },
        ],
        GatewayError::InvalidRequest,
    );
    let (o, sid) = root_session(&env, env.config(vec![env.root(&["echo"])]), &gw, vec![echo]).await;

    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Failed, "{r:?}");
    assert_eq!(r.output, None);
    assert_eq!(runs.load(Ordering::SeqCst), 0);
    assert_eq!(env.scalar("SELECT COUNT(*) FROM tool_invocations").await, 0);
    let h = history(&o, &sid).await;
    assert_eq!(h.len(), 1, "only the user input is committed: {h:?}");
}

/// AT-27 (runtime): ToolCallReady chỉ là preview; tool chỉ chạy sau response Finished và
/// invocation đã được persist.
#[tokio::test]
async fn at27_ready_preview_does_not_execute_before_finished_and_persist() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (echo, runs, _) = Probe::new("echo", Behavior::Echo);
    gw.push_response_streamed(
        vec![StreamEvent::ToolCallReady {
            id: "c1".into(),
            name: "echo".into(),
        }],
        ModelResponse {
            text: String::new(),
            finish_reason: "tool_use".into(),
            tool_calls: vec![ModelToolCall {
                id: "c1".into(),
                name: "echo".into(),
                arguments: json!({"text": "hi"}),
                signature: None,
            }],
            usage: None,
        },
    );
    gw.push_text("done");
    let (o, sid) = root_session(&env, env.config(vec![env.root(&["echo"])]), &gw, vec![echo]).await;
    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Completed);
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    assert_eq!(
        env.scalar("SELECT COUNT(*) FROM tool_invocations WHERE status = 'completed'")
            .await,
        1
    );
}

/// AT-36: hai tool trong một response → persist đủ rồi dispatch tuần tự; LLM step kế tiếp
/// chỉ sau cả hai result.
#[tokio::test]
async fn at36_two_tools_run_sequentially_before_the_next_llm_step() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (echo, runs, log) = Probe::new("echo", Behavior::Echo);
    gw.push_tool_calls(
        "",
        vec![
            ("a", "echo", json!({"text": "A"})),
            ("b", "echo", json!({"text": "B"})),
        ],
    );
    gw.push_text("both done");
    let (o, sid) = root_session(&env, env.config(vec![env.root(&["echo"])]), &gw, vec![echo]).await;
    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Completed);
    assert_eq!(runs.load(Ordering::SeqCst), 2);
    assert_eq!(
        *log.lock().unwrap(),
        ["start:A", "end:A", "start:B", "end:B"]
    );
    let reqs = gw.agent_requests();
    assert_eq!(reqs.len(), 2);
    let tools: Vec<_> = reqs[1]
        .messages
        .iter()
        .filter(|m| m.role == ModelRole::Tool)
        .map(|m| m.tool_call_id.clone().unwrap())
        .collect();
    assert_eq!(tools, ["a", "b"]);
}

/// Usage: số đo được persist; thiếu usage không phải lỗi và không bị bịa.
#[tokio::test]
async fn usage_is_recorded_when_reported_and_missing_usage_is_not_an_error() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_text_with_usage("measured", 120, 30);
    gw.push_text("unmeasured");
    let (o, sid) = root_session(&env, env.config(vec![env.root(&[])]), &gw, vec![]).await;

    let r1 = run_turn(&o, &sid, "one").await;
    assert_eq!(r1.status, RunStatus::Completed);
    assert_eq!(r1.steps, 1);
    assert_eq!(r1.input_tokens, 120);
    assert_eq!(r1.output_tokens, 30);
    assert_eq!(r1.total_tokens(), 150);
    let r2 = run_turn(&o, &sid, "two").await;
    assert_eq!(
        r2.status,
        RunStatus::Completed,
        "missing usage is not an error"
    );
    assert_eq!(r2.steps, 1);
    assert!(
        r2.input_tokens > 0 && r2.output_tokens > 0,
        "estimated: {r2:?}"
    );

    let mut c = env.sql().await;
    let rows = sqlx::query("SELECT input_tokens, output_tokens FROM agent_runs ORDER BY rowid")
        .fetch_all(&mut c)
        .await
        .unwrap();
    let pairs: Vec<(i64, i64)> = rows.iter().map(|r| (r.get(0), r.get(1))).collect();
    assert_eq!(pairs[0], (120, 30));
    assert!(pairs[1].0 > 0 && pairs[1].1 > 0, "{pairs:?}");
}

/// AT-11: child chạy >120 giây (clock tokio bị pause) qua nhiều tool call; không có deadline tổng của
/// child. Mỗi thao tác (100 s) vẫn nằm trong `tool_timeout` (120 s) của riêng nó.
#[tokio::test]
async fn at11_child_longer_than_120s_is_not_cut_by_a_whole_child_timeout() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (slow, runs, _) = Probe::new("slow", Behavior::Sleep(Duration::from_secs(100)));
    // root → child(slow, slow, final) → root final
    gw.push_tool_calls(
        "",
        vec![(
            "r1",
            "subagent",
            json!({ "agent": "worker", "description": "d", "prompt": "do the long job" }),
        )],
    );
    push_call(&gw, "w1", "slow", "one");
    push_call(&gw, "w2", "slow", "two");
    gw.push_text("child finished after a long time");
    gw.push_text("root done");
    let mut cfg = env.config(vec![env.root(&["subagent"]), env.worker(&["slow"])]);
    cfg.runtime.tool_timeout = Duration::from_secs(120);
    let (o, sid) = root_session(&env, cfg, &gw, vec![slow]).await;

    // Pause sau khi store/pool đã mở: clock ảo không được đụng vào bước khởi tạo SQLite.
    tokio::time::pause();
    let t0 = tokio::time::Instant::now();
    let r = run_turn(&o, &sid, "delegate").await;
    let elapsed = t0.elapsed();
    assert_eq!(r.status, RunStatus::Completed, "{r:?}");
    assert_eq!(r.output.as_deref(), Some("root done"));
    assert_eq!(runs.load(Ordering::SeqCst), 2);
    assert!(
        elapsed >= Duration::from_secs(200),
        "virtual clock must have advanced past 120s, got {elapsed:?}"
    );

    // Child kết thúc completed (không bị timeout toàn child).
    let child_status: String = {
        let mut c = env.sql().await;
        sqlx::query(
            "SELECT status FROM agent_runs WHERE session_id = \
             (SELECT child_session_id FROM tool_invocations WHERE tool_name = 'subagent')",
        )
        .fetch_one(&mut c)
        .await
        .unwrap()
        .get(0)
    };
    assert_eq!(child_status, "completed");
}

/// Per-operation timeout vẫn độc lập: một thao tác vượt `tool_timeout` thì bị cắt riêng.
#[tokio::test]
async fn at11_per_operation_timeout_still_applies_to_a_single_tool() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (slow, _, _) = Probe::new("slow", Behavior::Sleep(Duration::from_secs(150)));
    push_call(&gw, "c1", "slow", "x");
    gw.push_text("after timeout");
    let mut cfg = env.config(vec![env.root(&["slow"])]);
    cfg.runtime.tool_timeout = Duration::from_secs(120);
    let (o, sid) = root_session(&env, cfg, &gw, vec![slow]).await;

    tokio::time::pause();
    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Completed, "{r:?}");
    let h = history(&o, &sid).await;
    let tool = h.iter().find(|m| m.role == MessageRole::Tool).unwrap();
    assert!(tool.text.contains("TOOL_TIMEOUT"), "{}", tool.text);
}

#[tokio::test]
async fn a_tool_with_its_own_timeout_outlives_the_global_tool_timeout() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (slow, _, _) = Probe::new("slow", Behavior::Sleep(Duration::from_secs(150)));
    push_call(&gw, "c1", "slow", "x");
    gw.push_text("done");
    let mut cfg = env.config(vec![env.root(&["slow"])]);
    cfg.runtime.tool_timeout = Duration::from_secs(120);
    let tool = Arc::new(WithTimeout(slow, Duration::from_secs(200)));
    let (o, sid) = root_session(&env, cfg, &gw, vec![tool]).await;

    tokio::time::pause();
    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Completed, "{r:?}");
    let h = history(&o, &sid).await;
    let tool = h.iter().find(|m| m.role == MessageRole::Tool).unwrap();
    assert_eq!(tool.text, "slow:slept");
}

#[tokio::test]
async fn a_zero_tool_timeout_is_rejected_at_build() {
    let env = Env::new();
    let (slow, _, _) = Probe::new("slow", Behavior::Echo);
    let tool: Arc<dyn HostTool> = Arc::new(WithTimeout(slow, Duration::ZERO));
    let e = build_with(
        env.config(vec![env.root(&["slow"])]),
        &ScriptedGateway::new(),
        vec![tool],
    )
    .await
    .err()
    .unwrap();
    assert_eq!(e.reason().map(|r| r.as_str()), Some("INVALID_TIMEOUT"));
}

#[tokio::test]
async fn an_agent_context_limit_overrides_the_global_one() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (big, _, _) = Probe::new("big", Behavior::Big(2_000));
    for i in 0..8 {
        push_call(&gw, &format!("c{i}"), "big", &format!("n{i}"));
    }
    gw.push_text("final report");
    // Global giữ mặc định (100k token): chỉ giới hạn riêng của agent mới ép compaction.
    let mut cfg = env.config(vec![env.root(&["big"]).with_context_limit_tokens(3_000)]);
    cfg.runtime.compaction_threshold_percent = 50;
    cfg.runtime.compaction_keep_recent = 2;
    let (o, sid) = root_session(&env, cfg, &gw, vec![big]).await;

    let r = run_turn(&o, &sid, OBJECTIVE).await;
    assert_eq!(r.status, RunStatus::Completed, "{r:?}");
    assert!(
        !checkpoints(&env).await.is_empty(),
        "the agent limit must trigger compaction"
    );
}

#[tokio::test]
async fn a_zero_agent_context_limit_is_rejected_at_build() {
    let env = Env::new();
    let cfg = env.config(vec![env.root(&[]).with_context_limit_tokens(0)]);
    let e = build_with(cfg, &ScriptedGateway::new(), vec![])
        .await
        .err()
        .unwrap();
    assert_eq!(
        e.reason().map(|r| r.as_str()),
        Some("INVALID_RUNTIME_CONFIG")
    );
}

#[tokio::test]
async fn root_slot_released() {
    let env = Env::new();
    let gw = ScriptedGateway::new();

    // Hai root đầu gọi subagent; mỗi child gặp lỗi Auth -> rơi vào waiting_user.
    // Root thứ ba chỉ cần trả lời text ngay.
    gw.push_tool_calls(
        "",
        vec![(
            "r1",
            "subagent",
            json!({ "agent": "worker", "description": "d1", "prompt": "work 1" }),
        )],
    );
    gw.push_error(GatewayError::Auth);
    gw.push_tool_calls(
        "",
        vec![(
            "r2",
            "subagent",
            json!({ "agent": "worker", "description": "d2", "prompt": "work 2" }),
        )],
    );
    gw.push_error(GatewayError::Auth);
    gw.push_text("third root finished without waiting");

    let mut cfg = env.config(vec![env.root(&["subagent"]), env.worker(&[])]);
    cfg.runtime.max_concurrent_root_runs = Some(2);
    cfg.set_fast_retries(0);
    let o = build(cfg, &gw, vec![]).await;

    let s1 = o.sessions().create(&alice(), "root").await.unwrap();
    let s2 = o.sessions().create(&alice(), "root").await.unwrap();
    let s3 = o.sessions().create(&alice(), "root").await.unwrap();

    let _t1 = o.sessions().submit(&alice(), &s1, "first").await.unwrap();
    // Chờ child thứ nhất vào waiting_user để thứ tự kịch bản gateway hoàn toàn tất định.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while env
        .scalar("SELECT COUNT(*) FROM agent_runs WHERE status = 'waiting_user'")
        .await
        < 1
    {
        assert!(std::time::Instant::now() < deadline, "child 1 not waiting");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let _t2 = o.sessions().submit(&alice(), &s2, "second").await.unwrap();
    while env
        .scalar("SELECT COUNT(*) FROM agent_runs WHERE status = 'waiting_user'")
        .await
        < 2
    {
        assert!(std::time::Instant::now() < deadline, "child 2 not waiting");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    // Dù cả s1 và s2 vẫn đang 'running' (đợi con đang chờ), slot của chúng được coi là parked,
    // nên s3 vẫn được chạy và hoàn thành với giới hạn max_concurrent_root_runs = 2.
    let r3 = run_turn(&o, &s3, "third").await;
    assert_eq!(r3.status, RunStatus::Completed);
    assert_eq!(
        r3.output.as_deref(),
        Some("third root finished without waiting")
    );
    o.shutdown().await.unwrap();
}
