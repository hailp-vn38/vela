use super::support::*;
use orchestrator::test_support::ScriptedGateway;
use orchestrator::{GatewayError, RunStatus, ToolEffect};
use serde_json::{Value, json};
use sqlx::Row;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[tokio::test]
async fn requires_tools_metadata_does_not_grant_tools_or_change_loaded_skill_content() {
    let env = Env::new();
    let skill_dir = env.skills().join("alpha");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: alpha\ndescription: desc of alpha\nrequires_tools: wiki_page_write\n---\nALPHA-BODY unchanged\n",
    )
    .unwrap();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("c1", "skill", json!({"id": "alpha"}))]);
    gw.push_text("used alpha");
    let cfg = env.config().with_skills_dir(env.skills());
    let o = build(cfg, env.agent(&["skill"], &["alpha"]), &gw, vec![]).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();

    let result = run_turn(&o, &sid, "use alpha").await;
    assert_eq!(result.status, RunStatus::Completed);
    let requests = gw.requests();
    let names: Vec<_> = requests[0].tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, vec!["skill"], "requires_tools must not grant tools");
    assert!(tool_texts(&requests[1])[0].contains("ALPHA-BODY unchanged"));
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn at28_result_committed_and_progress_not_persisted() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (t, runs) = Probe::new("echo_tool", ToolEffect::ReadOnly, Behavior::Echo);
    gw.push_tool_calls("", vec![("c1", "echo_tool", json!({"text": "hi"}))]);
    gw.push_text("final");
    let (o, sid) = one_session(&env, &gw, vec![t], env.agent(&["echo_tool"], &[])).await;
    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Completed);
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    let h = history(&o, &sid).await;
    assert_eq!(tool_messages(&h)[0].text, "echo_tool:hi");

    let mut c = env.sql().await;
    let row = sqlx::query("SELECT status, result_json, error_code FROM tool_invocations")
        .fetch_one(&mut c)
        .await
        .unwrap();
    assert_eq!(row.get::<String, _>(0), "completed");
    let result: Value = serde_json::from_str(&row.get::<String, _>(1)).unwrap();
    assert_eq!(result["content"], "echo_tool:hi");
    assert!(
        !row.get::<String, _>(1).contains("working"),
        "progress must not be persisted"
    );
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn at33_settle_failure_never_replays_tool() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (t, runs) = Probe::new("mutate", ToolEffect::Mutating, Behavior::Echo);
    gw.push_tool_calls("", vec![("c1", "mutate", json!({"text": "a"}))]);
    gw.push_text("never reached");
    let (o, sid) = one_session(&env, &gw, vec![t], env.agent(&["mutate"], &[])).await;

    // Fault: writing the tool message aborts, so the settle cannot commit.
    let mut c = env.sql().await;
    sqlx::query(
        "CREATE TRIGGER block_tool_msg BEFORE INSERT ON messages WHEN NEW.role='tool' \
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
    assert!(r.final_message_id.is_none());

    // Several sweeps later the tool has not been replayed and the model not called again.
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(runs.load(Ordering::SeqCst), 1, "mutating tool replayed");
    assert_eq!(gw.call_count(), 1);
    assert!(tool_messages(&history(&o, &sid).await).is_empty());
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn at35_gateway_error_persists_no_invocation_and_runs_no_tool() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (t, runs) = Probe::new("echo_tool", ToolEffect::ReadOnly, Behavior::Echo);
    gw.push_error(GatewayError::InvalidRequest);
    let (o, sid) = one_session(&env, &gw, vec![t], env.agent(&["echo_tool"], &[])).await;
    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Failed);
    assert_eq!(runs.load(Ordering::SeqCst), 0);
    let mut c = env.sql().await;
    let n: i64 = sqlx::query("SELECT COUNT(*) FROM tool_invocations")
        .fetch_one(&mut c)
        .await
        .unwrap()
        .get(0);
    assert_eq!(n, 0);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn hallucinated_subagent_is_unavailable_in_m2() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "",
        vec![("c1", "subagent", json!({"agent": "x", "task": "y"}))],
    );
    gw.push_text("done");
    let (o, sid) = one_session(&env, &gw, vec![], env.agent(&["subagent"], &[])).await;
    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Completed);
    assert!(gw.requests()[0].tools.iter().all(|t| t.name != "subagent"));
    let h = history(&o, &sid).await;
    assert!(tool_messages(&h)[0].text.contains("TOOL_UNAVAILABLE"));
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn tool_timeout_and_panic_are_classified_by_effect() {
    // ReadOnly timeout and panic become technical results; the run continues.
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let sleep = Behavior::Sleep(Duration::from_secs(5));
    let (slow, _) = Probe::new("slow_ro", ToolEffect::ReadOnly, sleep);
    let (pan, _) = Probe::new("panic_ro", ToolEffect::ReadOnly, Behavior::Panic);
    gw.push_tool_calls(
        "",
        vec![
            ("c1", "slow_ro", json!({"text": "a"})),
            ("c2", "panic_ro", json!({"text": "b"})),
        ],
    );
    gw.push_text("done");
    let mut cfg = env.config();
    cfg.runtime.tool_timeout = Duration::from_millis(150);
    let agent = env.agent(&["slow_ro", "panic_ro"], &[]);
    let o = build(cfg, agent, &gw, vec![slow, pan]).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Completed);
    let h = history(&o, &sid).await;
    let tools = tool_messages(&h);
    assert!(tools[0].text.contains("TOOL_TIMEOUT"));
    assert!(tools[1].text.contains("TOOL_PANICKED"));
    o.shutdown().await.unwrap();

    // Mutating timeout: outcome unknown, run Interrupted, no replay.
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (slow, runs) = Probe::new("slow_mut", ToolEffect::Mutating, sleep);
    gw.push_tool_calls("", vec![("c1", "slow_mut", json!({"text": "a"}))]);
    gw.push_text("never");
    let mut cfg = env.config();
    cfg.runtime.tool_timeout = Duration::from_millis(150);
    let o = build(cfg, env.agent(&["slow_mut"], &[]), &gw, vec![slow]).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let r = run_turn(&o, &sid, "go").await;
    assert_eq!(r.status, RunStatus::Interrupted);
    assert_eq!(
        r.error.as_ref().map(|e| e.code.as_str()),
        Some("TOOL_OUTCOME_UNKNOWN")
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    assert_eq!(gw.call_count(), 1);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn shutdown_waits_for_cooperative_tool_and_commits_its_result() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (t, runs) = Probe::new("coop", ToolEffect::ReadOnly, Behavior::UntilCancelled);
    gw.push_tool_calls("", vec![("c1", "coop", json!({"text": "a"}))]);
    gw.push_text("never");
    let (o, sid) = one_session(&env, &gw, vec![t], env.agent(&["coop"], &[])).await;
    let turn = o.sessions().submit(&alice(), &sid, "go").await.unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while runs.load(Ordering::SeqCst) == 0 {
        assert!(tokio::time::Instant::now() < deadline, "tool never started");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    o.shutdown().await.unwrap();

    // The cooperative tool saw the cancel, finished, and its result was committed once.
    let mut c = env.sql().await;
    let row = sqlx::query("SELECT status, result_json FROM tool_invocations")
        .fetch_one(&mut c)
        .await
        .unwrap();
    assert_eq!(row.get::<String, _>(0), "completed");
    let result: Value = serde_json::from_str(&row.get::<String, _>(1)).unwrap();
    assert_eq!(result["content"], "stopped");
    assert_eq!(gw.call_count(), 1, "no LLM step after cancel");

    // The interrupted attempt resumes on the next start: the committed result is kept and the
    // tool is not run again.
    let (t2, runs2) = Probe::new("coop", ToolEffect::ReadOnly, Behavior::UntilCancelled);
    let o2 = build(
        env.config(),
        env.agent(&["coop"], &[]),
        &ScriptedGateway::new(),
        vec![t2],
    )
    .await;
    let r = wait_terminal(&o2, &sid, &turn.turn_id).await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(r.attempt, 1);
    let h = history(&o2, &sid).await;
    assert_eq!(
        tool_messages(&h).len(),
        1,
        "the tool result is not duplicated"
    );
    assert_eq!(tool_messages(&h)[0].text, "stopped");
    assert_eq!(runs2.load(Ordering::SeqCst), 0);
    o2.shutdown().await.unwrap();
}

#[tokio::test]
async fn tool_executor_definitions_and_prepare_reflect_live_descriptor_changes() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let state = Arc::new(Mutex::new((
        "Active provider: video_engine (max 10s/clip)".to_owned(),
        vec!["clip10".to_owned()],
    )));
    let dyn_tool: Arc<dyn orchestrator::HostTool> = Arc::new(DynamicSchemaTool {
        state: state.clone(),
    });
    let (o, sid) = one_session(
        &env,
        &gw,
        vec![dyn_tool],
        env.agent(&["dynamic_video"], &[]),
    )
    .await;

    gw.push_tool_calls(
        "",
        vec![("c1", "dynamic_video", json!({ "mode": "clip10" }))],
    );
    gw.push_text("turn 1 done");
    assert_eq!(
        run_turn(&o, &sid, "turn 1").await.status,
        RunStatus::Completed
    );
    let first = gw.requests();
    let advertised = first[0]
        .tools
        .iter()
        .find(|t| t.name == "dynamic_video")
        .unwrap();
    assert_eq!(
        advertised.description,
        "Active provider: video_engine (max 10s/clip)"
    );

    // Switch constraints at runtime without rebuilding the orchestrator.
    *state.lock().unwrap() = (
        "Active provider: builtin (max 60s/clip)".to_owned(),
        vec!["full60".to_owned()],
    );
    gw.push_tool_calls(
        "",
        vec![
            ("c2_bad", "dynamic_video", json!({ "mode": "clip10" })),
            ("c2_ok", "dynamic_video", json!({ "mode": "full60" })),
        ],
    );
    gw.push_text("turn 2 done");
    assert_eq!(
        run_turn(&o, &sid, "turn 2").await.status,
        RunStatus::Completed
    );

    let reqs = gw.requests();
    let advertised = reqs
        .last()
        .unwrap()
        .tools
        .iter()
        .find(|t| t.name == "dynamic_video")
        .unwrap();
    assert_eq!(
        advertised.description,
        "Active provider: builtin (max 60s/clip)"
    );
    let h = history(&o, &sid).await;
    let tools = tool_messages(&h);
    assert!(
        tools[1].text.contains("INVALID_ARGUMENTS"),
        "{}",
        tools[1].text
    );
    assert!(
        tools[2].text.contains("ran mode=full60"),
        "{}",
        tools[2].text
    );
    o.shutdown().await.unwrap();
}
