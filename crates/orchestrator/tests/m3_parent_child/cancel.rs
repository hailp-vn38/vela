use super::support::*;

#[tokio::test]
async fn cancel_parent_cancels_active_child() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (wait, runs) = Probe::new("wait", ToolEffect::ReadOnly, Behavior::UntilCancelled);
    gw.push_tool_calls(
        "",
        vec![("c1", "subagent", sub_new("reviewer", "wait for me"))],
    );
    gw.push_tool_calls("", vec![("k1", "wait", json!({"text": "x"}))]);
    gw.push_text("never reached");
    let (o, sid) = root_with_reviewer(&env, &gw, &["subagent"], &["wait"], vec![wait]).await;

    let turn = o.sessions().submit(&alice(), &sid, "go").await.unwrap();
    wait_until(|| runs.load(Ordering::SeqCst) == 1).await;
    let child = links(&env, &sid).await[0].child_session_id.clone().unwrap();

    o.sessions().cancel(&alice(), &sid).await.unwrap();

    let parent = wait_terminal(&o, &alice(), &sid, &turn.turn_id).await;
    assert_eq!(parent.status, RunStatus::Cancelled, "{parent:?}");
    let mut conn = env.sql().await;
    // The child's worker records its own cancel, which can land just after the parent's.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let child_status = loop {
        let status: String =
            sqlx::query_scalar("SELECT status FROM agent_runs WHERE session_id = ?1")
                .bind(&child)
                .fetch_one(&mut conn)
                .await
                .unwrap();
        if status != "running" || std::time::Instant::now() > deadline {
            break status;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert_eq!(
        child_status, "cancelled",
        "the active child follows its parent"
    );
    let parent_tools = tool_texts(&history(&o, &sid).await);
    assert!(
        parent_tools.is_empty(),
        "no invented child result: {parent_tools:?}"
    );
    assert_eq!(gw.call_count(), 2, "no model call after the cancel");
    o.shutdown().await.unwrap();
}
