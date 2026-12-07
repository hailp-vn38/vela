use super::*;

/// Builds an orchestrator whose only tool hangs forever, runs one turn into it and crashes.
async fn crash_inside_tool(env: &Env, effect: ToolEffect) -> (String, String) {
    let (hang, runs) = Probe::new("job", effect, Behavior::Ignore(Duration::from_secs(3600)));
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("c1", "job", json!({"text": "go"}))]);
    let o = build(env.config(env.agents(&["job"])), &gw, vec![hang])
        .await
        .unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let turn = o
        .sessions()
        .submit(&alice(), &sid, "start the job")
        .await
        .unwrap();
    wait_until(|| runs.load(Ordering::SeqCst) == 1).await;
    o.crash().await;
    (sid, turn.turn_id)
}

#[tokio::test]
async fn crash_mid_tool_recovers_on_next_build() {
    let env = Env::new();
    let (sid, turn) = crash_inside_tool(&env, ToolEffect::ReadOnly).await;

    // A replay-safe tool is run again by the next attempt of the same turn.
    let (job, runs) = Probe::new("job", ToolEffect::ReadOnly, Behavior::Echo);
    let gw = ScriptedGateway::new();
    gw.push_text("job finished");
    let o = build(env.config(env.agents(&["job"])), &gw, vec![job])
        .await
        .unwrap();
    let r = wait_terminal(&o, &sid, &turn).await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(r.attempt, 1, "same turn, new attempt");
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    assert_eq!(tool_texts(&history(&o, &sid).await), ["job:go"]);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn crash_mid_mutating_tool_blocks_instead_of_replaying() {
    let env = Env::new();
    let (sid, turn) = crash_inside_tool(&env, ToolEffect::Mutating).await;

    let (job, runs) = Probe::new("job", ToolEffect::Mutating, Behavior::Echo);
    let gw = ScriptedGateway::new();
    let o = build(env.config(env.agents(&["job"])), &gw, vec![job])
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let r = o.sessions().result(&alice(), &sid, &turn).await.unwrap();
    assert_eq!(r.status, RunStatus::Interrupted);
    assert_eq!(r.error.unwrap().code, "TOOL_OUTCOME_UNKNOWN");
    assert_eq!(
        runs.load(Ordering::SeqCst),
        0,
        "the tool must not run again"
    );
    assert_eq!(gw.call_count(), 0);
    o.shutdown().await.unwrap();
}
