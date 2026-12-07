use super::support::*;

/// AT-19: không cấu hình `steps`, model gọi >100 steps → chạy tới final.
#[tokio::test]
async fn at19_no_steps_cap_runs_past_one_hundred_steps() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (echo, runs, _) = Probe::new("echo", Behavior::Echo);
    for i in 0..105 {
        push_call(&gw, &format!("c{i}"), "echo", &format!("n{i}"));
    }
    gw.push_text("all done");
    let (o, sid) = root_session(&env, env.config(vec![env.root(&["echo"])]), &gw, vec![echo]).await;

    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Completed, "{r:?}");
    assert_eq!(r.output.as_deref(), Some("all done"));
    assert_eq!(runs.load(Ordering::SeqCst), 105);
    assert_eq!(env.scalar("SELECT steps FROM agent_runs").await, 106);
    assert_eq!(gw.agent_requests().len(), 106);
    // Mọi request đều còn tools: không có cap ngầm.
    assert!(gw.agent_requests().iter().all(|r| !r.tools.is_empty()));
}

pub(super) fn capped_agent(env: &Env) -> AgentDefinition {
    env.root(&["echo"]).with_steps(5)
}

/// AT-20: `steps=5` → tới cap không còn tool; text-only progress; không tự tạo run mới.
#[tokio::test]
async fn at20_steps_cap_ends_with_text_only_progress_and_no_new_run() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (echo, runs, _) = Probe::new("echo", Behavior::Echo);
    for i in 0..5 {
        push_call(&gw, &format!("c{i}"), "echo", &format!("n{i}"));
    }
    gw.push_text("progress: did 5 things; remaining: the rest");
    let (o, sid) = root_session(&env, env.config(vec![capped_agent(&env)]), &gw, vec![echo]).await;

    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(
        r.status,
        RunStatus::Completed,
        "cap is not a technical error"
    );
    assert_eq!(
        r.error.as_ref().map(|e| e.code.as_str()),
        Some("STEP_LIMIT_REACHED"),
        "a capped turn must not look like a finished task"
    );
    assert_eq!(
        r.output.as_deref(),
        Some("progress: did 5 things; remaining: the rest")
    );
    assert_eq!(runs.load(Ordering::SeqCst), 5);

    let reqs = gw.agent_requests();
    assert_eq!(reqs.len(), 6);
    assert!(reqs[..5].iter().all(|r| !r.tools.is_empty()));
    let last = &reqs[5];
    assert!(last.tools.is_empty(), "no tools once the cap is reached");
    let guidance = last.messages.last().unwrap();
    assert_eq!(guidance.role, ModelRole::User);
    assert!(guidance.text.contains("step limit"), "{}", guidance.text);
    assert_pairs_complete(last);

    assert_eq!(env.scalar("SELECT COUNT(*) FROM agent_runs").await, 1);
    // Guidance chỉ là context tạm: không phải input của user trong transcript.
    let users = history(&o, &sid)
        .await
        .into_iter()
        .filter(|m| m.role == MessageRole::User)
        .count();
    assert_eq!(users, 1);

    // Session vẫn mở: follow-up được nhận như một turn mới.
    gw.push_text("second turn");
    let r2 = run_turn(&o, &sid, "continue").await;
    assert_eq!(r2.status, RunStatus::Completed);
    assert_ne!(r2.turn_id, r.turn_id);
}

/// Lỗi tạm thời rải rác trong một turn dài không được cộng dồn: chỉ các attempt liên tiếp không
/// tạo được step mới tính vào `max_resume_attempts`.
#[tokio::test]
async fn retry_limit_counts_only_attempts_without_progress() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (echo, runs, _) = Probe::new("echo", Behavior::Echo);
    for i in 0..4 {
        push_call(&gw, &format!("c{i}"), "echo", &format!("n{i}"));
        gw.push_error(GatewayError::Timeout);
    }
    gw.push_text("finished after scattered failures");
    let mut cfg = env.config(vec![env.root(&["echo"])]);
    cfg.runtime.max_resume_attempts = 2;
    cfg.set_fast_retries(0);
    let (o, sid) = root_session(&env, cfg, &gw, vec![echo]).await;

    let turn = o.sessions().submit(&alice(), &sid, "go").await.unwrap();
    let done = loop {
        let r = o
            .sessions()
            .result(&alice(), &sid, &turn.turn_id)
            .await
            .unwrap();
        match r.status {
            RunStatus::Running => tokio::time::sleep(Duration::from_millis(10)).await,
            RunStatus::WaitingRetry => o.sessions().resume_waiting(&alice(), &sid).await.unwrap(),
            _ => break r,
        }
    };
    assert_eq!(done.status, RunStatus::Completed, "{done:?}");
    assert_eq!(
        done.attempt, 4,
        "four attempts past the old lifetime cap of 2"
    );
    assert_eq!(runs.load(Ordering::SeqCst), 4);
}

/// Không có tiến độ thì vẫn bị chặn đúng tại `max_resume_attempts`.
#[tokio::test]
async fn retry_limit_still_stops_a_turn_that_makes_no_progress() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_errors(10, GatewayError::Timeout);
    let mut cfg = env.config(vec![env.root(&[])]);
    cfg.runtime.max_resume_attempts = 2;
    cfg.set_fast_retries(0);
    let (o, sid) = root_session(&env, cfg, &gw, vec![]).await;

    let turn = o.sessions().submit(&alice(), &sid, "go").await.unwrap();
    let done = loop {
        let r = o
            .sessions()
            .result(&alice(), &sid, &turn.turn_id)
            .await
            .unwrap();
        match r.status {
            RunStatus::Running => tokio::time::sleep(Duration::from_millis(10)).await,
            RunStatus::WaitingRetry => o.sessions().resume_waiting(&alice(), &sid).await.unwrap(),
            _ => break r,
        }
    };
    assert_eq!(done.status, RunStatus::Failed, "{done:?}");
    assert_eq!(done.attempt, 2);
}

/// Cap: model vẫn trả tool call dù không có tool → bỏ call, không execute, không persist.
#[tokio::test]
async fn at20_tool_calls_at_the_cap_are_ignored() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (echo, runs, _) = Probe::new("echo", Behavior::Echo);
    for i in 0..5 {
        push_call(&gw, &format!("c{i}"), "echo", &format!("n{i}"));
    }
    gw.push_tool_calls("still working", vec![("c9", "echo", json!({"text": "x"}))]);
    let (o, sid) = root_session(&env, env.config(vec![capped_agent(&env)]), &gw, vec![echo]).await;

    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Completed);
    assert_eq!(r.output.as_deref(), Some("still working"));
    assert_eq!(runs.load(Ordering::SeqCst), 5, "capped call must not run");
    assert_eq!(env.scalar("SELECT COUNT(*) FROM tool_invocations").await, 5);
}

/// Cap mà model không trả text → text cố định nêu rõ giới hạn, không để output rỗng.
#[tokio::test]
async fn at20_capped_response_without_text_gets_an_explicit_fallback() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (echo, _, _) = Probe::new("echo", Behavior::Echo);
    for i in 0..5 {
        push_call(&gw, &format!("c{i}"), "echo", "n");
    }
    gw.push_text("");
    let (o, sid) = root_session(&env, env.config(vec![capped_agent(&env)]), &gw, vec![echo]).await;
    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Completed);
    assert!(r.output.unwrap().contains("step limit"));
}

/// Kịch bản: `n` bước tool với output lớn rồi final. Root dùng `small_context`.
pub(super) async fn long_work(
    env: &Env,
    gw: &Arc<ScriptedGateway>,
    steps: usize,
) -> (Orchestrator, String, Arc<AtomicUsize>) {
    let (big, runs, _) = Probe::new("big", Behavior::Big(2_000));
    for i in 0..steps {
        push_call(gw, &format!("c{i}"), "big", &format!("n{i}"));
    }
    gw.push_text("final report");
    let cfg = env.small_context(vec![env.root(&["big"])]);
    let (o, sid) = root_session(env, cfg, gw, vec![big]).await;
    (o, sid, runs)
}

pub(super) async fn checkpoints(env: &Env) -> Vec<Value> {
    let mut c = env.sql().await;
    sqlx::query("SELECT content_json FROM messages WHERE role = 'compaction' ORDER BY sequence")
        .fetch_all(&mut c)
        .await
        .unwrap()
        .iter()
        .map(|r| serde_json::from_str(&r.get::<String, _>(0)).unwrap())
        .collect()
}

/// AT-21: gần context limit → persist checkpoint, giữ original history, giữ tool pairs.
#[tokio::test]
async fn at21_near_limit_persists_checkpoint_keeps_history_and_pairs() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (o, sid, runs) = long_work(&env, &gw, 8).await;

    let r = run_turn(&o, &sid, OBJECTIVE).await;
    assert_eq!(r.status, RunStatus::Completed, "{r:?}");
    assert_eq!(runs.load(Ordering::SeqCst), 8);

    let cps = checkpoints(&env).await;
    assert!(!cps.is_empty(), "a checkpoint must be persisted");
    assert_eq!(cps[0]["version"], 1);
    assert!(cps[0]["summary"].as_str().unwrap().contains("SUMMARY"));
    assert_eq!(cps[0]["model_ref"], "fake/model-x");

    // Original history còn nguyên: user + (assistant + tool)×8 + final.
    let h = history(&o, &sid).await;
    assert_eq!(h.len(), 1 + 8 * 2 + 1);
    assert_eq!(
        env.scalar("SELECT COUNT(*) FROM messages WHERE role = 'tool'")
            .await,
        8
    );

    // Request sau checkpoint bắt đầu bằng summary, mang objective, không dangling pair và
    // nhỏ hơn request không nén tương ứng.
    let reqs = gw.agent_requests();
    let after: Vec<_> = reqs
        .iter()
        .filter(|r| r.messages[0].text.contains("<conversation_summary>"))
        .collect();
    assert!(!after.is_empty());
    for req in &reqs {
        assert_pairs_complete(req);
    }
    let first = &after[0].messages[0];
    assert_eq!(first.role, ModelRole::User);
    assert!(first.text.contains("SUMMARY: condensed"));
    assert!(first.text.contains(OBJECTIVE), "objective must survive");

    // Summary request: không tools, chỉ có exchange settled, cùng provider/model.
    let sums = gw.summary_requests();
    assert!(!sums.is_empty());
    assert!(sums[0].tools.is_empty());
    assert_eq!(sums[0].model_id, "model-x");
}

/// AT-44: một active turn vượt threshold nhiều lần → compact prefix lặp lại, objective và
/// tool pairs vẫn đủ, không cần turn hoàn tất trước đó.
#[tokio::test]
async fn at44_repeated_compaction_inside_one_active_turn() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (o, sid, _) = long_work(&env, &gw, 14).await;

    let r = run_turn(&o, &sid, OBJECTIVE).await;
    assert_eq!(r.status, RunStatus::Completed, "{r:?}");
    assert_eq!(
        env.scalar("SELECT COUNT(DISTINCT turn_id) FROM agent_runs")
            .await,
        1
    );

    let cps = checkpoints(&env).await;
    assert!(
        cps.len() >= 2,
        "expected repeated compaction, got {}",
        cps.len()
    );
    let frontiers: Vec<u64> = cps
        .iter()
        .map(|c| c["keep_from_sequence"].as_u64().unwrap())
        .collect();
    assert!(frontiers.windows(2).all(|w| w[0] < w[1]), "{frontiers:?}");
    // Compaction sau gộp summary trước (summarizer nhận <previous_summary>).
    let sums = gw.summary_requests();
    assert!(sums.len() >= 2);
    assert!(sums[1].messages[0].text.contains("<previous_summary>"));

    let reqs = gw.agent_requests();
    for req in &reqs {
        assert_pairs_complete(req);
    }
    let last = reqs.last().unwrap();
    assert!(last.messages[0].text.contains(OBJECTIVE));
    // Context cuối bị chặn bởi checkpoint: ngắn hơn nhiều so với toàn bộ transcript.
    assert!(last.messages.len() < 2 + 14 * 2);
}

/// Compaction chủ động lỗi (summarizer hỏng) không làm hỏng run.
#[tokio::test]
async fn failed_proactive_compaction_does_not_fail_the_run() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    for _ in 0..6 {
        gw.push_summary(Err(GatewayError::Provider));
    }
    let (o, sid, _) = long_work(&env, &gw, 6).await;
    let r = run_turn(&o, &sid, OBJECTIVE).await;
    assert_eq!(r.status, RunStatus::Completed, "{r:?}");
    assert!(checkpoints(&env).await.is_empty());
    assert!(!gw.summary_requests().is_empty());
}

/// AT-22: provider báo overflow → compact + retry đúng một lần → thành công.
#[tokio::test]
async fn at22_overflow_compacts_and_retries_once() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (big, _, _) = Probe::new("big", Behavior::Big(10));
    for i in 0..4 {
        push_call(&gw, &format!("c{i}"), "big", &format!("n{i}"));
    }
    gw.push_error(GatewayError::ContextOverflow); // step 5 bị từ chối
    gw.push_text("recovered");
    // Context rất lớn so với ngưỡng nên không compact chủ động; chỉ overflow mới kích hoạt.
    let mut cfg = env.config(vec![env.root(&["big"])]);
    cfg.runtime.compaction_keep_recent = 2;
    let (o, sid) = root_session(&env, cfg, &gw, vec![big]).await;

    let r = run_turn(&o, &sid, OBJECTIVE).await;
    assert_eq!(r.status, RunStatus::Completed, "{r:?}");
    assert_eq!(r.output.as_deref(), Some("recovered"));
    assert_eq!(checkpoints(&env).await.len(), 1);
    assert_eq!(gw.summary_requests().len(), 1);
    let reqs = gw.agent_requests();
    assert_eq!(reqs.len(), 6, "4 steps + rejected + retry");
    assert!(reqs[5].messages[0].text.contains("<conversation_summary>"));
    assert!(reqs[5].messages[0].text.contains(OBJECTIVE));
    assert_pairs_complete(&reqs[5]);
}

/// AT-22: vẫn overflow sau khi compact → lỗi recoverable `CONTEXT_LIMIT`, không retry thêm.
#[tokio::test]
async fn at22_persistent_overflow_fails_recoverably_after_one_retry() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (big, _, _) = Probe::new("big", Behavior::Big(10));
    for i in 0..4 {
        push_call(&gw, &format!("c{i}"), "big", &format!("n{i}"));
    }
    gw.push_error(GatewayError::ContextOverflow);
    gw.push_error(GatewayError::ContextOverflow);
    gw.push_text("never reached");
    let (o, sid) = root_session(&env, env.config(vec![env.root(&["big"])]), &gw, vec![big]).await;

    let r = run_turn(&o, &sid, OBJECTIVE).await;
    assert_eq!(r.status, RunStatus::Failed, "{r:?}");
    assert_eq!(r.error.as_ref().unwrap().code, "CONTEXT_LIMIT");
    assert_eq!(gw.agent_requests().len(), 6, "exactly one retry");
    assert_eq!(gw.summary_requests().len(), 1);

    // Recoverable: session vẫn dùng được cho turn kế tiếp.
    let after = run_turn(&o, &sid, "try again").await;
    assert_eq!(after.output.as_deref(), Some("never reached"));
}

/// AT-22: không có gì để nén (một turn rất ngắn) → fail ngay, không gọi summarizer.
#[tokio::test]
async fn at22_overflow_with_nothing_to_compact_fails_without_summarizing() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_error(GatewayError::ContextOverflow);
    let (o, sid) = root_session(&env, env.config(vec![env.root(&[])]), &gw, vec![]).await;
    let r = run_turn(&o, &sid, "huge input").await;
    assert_eq!(r.status, RunStatus::Failed);
    assert_eq!(r.error.unwrap().code, "CONTEXT_LIMIT");
    assert!(gw.summary_requests().is_empty());
}
