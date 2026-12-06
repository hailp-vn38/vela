use super::observer::*;
use super::support::*;

#[tokio::test]
async fn progress_percent_is_optional_and_clamped() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_response(call("c1", "probe", probe_args()));
    gw.push_text("done");
    let (probe, _) = Probe::new("probe", ToolEffect::ReadOnly, Behavior::Percent);
    let (o, sid) = single(&env, &gw, Some(probe)).await;
    let col = collect(o.subscribe(&alice(), &sid).await.unwrap());
    assert_eq!(run_turn(&o, &sid, "go").await, RunStatus::Completed);
    col.wait_for("run.completed", |e| {
        e.iter().any(|x| x.event_type == "run.completed")
    })
    .await;
    let progress = col.of("tool.progress");
    assert_eq!(progress.len(), 2);
    assert!(progress[0].payload.get("percent").is_none());
    assert_eq!(progress[1].payload["percent"], json!(100));
}
