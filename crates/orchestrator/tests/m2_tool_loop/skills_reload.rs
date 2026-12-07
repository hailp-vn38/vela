//! Skill catalog tolerance, reload and the per-run pinned snapshot (ported from `m2_tools_skills`).
use super::support::*;
use orchestrator::test_support::ScriptedGateway;
use orchestrator::{ConfigReason, RunStatus, ToolEffect};
use serde_json::json;
use std::sync::atomic::Ordering;
use std::time::Duration;

fn add_skill(env: &Env, id: &str, name: &str, body: &str) {
    let dir = env.skills().join(id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: desc of {name}\n---\n{body}\n"),
    )
    .unwrap();
}

#[tokio::test]
async fn startup_tolerates_unknown_and_duplicate_skill_configuration() {
    let env = Env::new();
    add_skill(&env, "alpha", "alpha", "body");
    let gw = ScriptedGateway::new();

    // An agent may name a skill that does not exist: the build succeeds and the model never sees it.
    let cfg = env.config().with_skills_dir(env.skills());
    let o = build(cfg, env.agent(&["skill"], &["missing"]), &gw, vec![]).await;
    gw.push_text("ok");
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let result = run_turn(&o, &sid, "hello").await;
    assert_eq!(result.status, RunStatus::Completed);
    assert!(!gw.requests()[0].system.contains("<id>alpha</id>"));
    assert!(!gw.requests()[0].system.contains("<id>missing</id>"));
    o.shutdown().await.unwrap();

    // Two skills with the same frontmatter name: the first by id wins, the other is skipped.
    add_skill(&env, "alpha2", "alpha", "body");
    let cfg = env.config().with_skills_dir(env.skills());
    let o = build(cfg, env.agent(&["skill"], &["alpha"]), &gw, vec![]).await;
    let scan = o.skills().scan().await.unwrap();
    assert_eq!(
        scan.skills
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        vec!["alpha"]
    );
    assert!(scan.skipped.iter().any(|(id, _)| id == "alpha2"));
    o.shutdown().await.unwrap();

    // A skills directory that does not exist is a configuration error.
    let cfg = env
        .config()
        .with_skills_dir(env.skills().join("missing-root"));
    let error = orchestrator::Orchestrator::builder(cfg)
        .gateway(gw.clone())
        .agents(vec![env.agent(&["skill"], &[])])
        .build()
        .await
        .err()
        .unwrap();
    assert_eq!(error.reason(), Some(ConfigReason::InvalidSkillsDir));
}

#[tokio::test]
async fn reload_skills_discovers_new_edited_and_deleted_skills_and_skips_malformed() {
    let env = Env::new();
    add_skill(&env, "alpha", "alpha", "ALPHA-V1");
    let gw = ScriptedGateway::new();
    let cfg = env.config().with_skills_dir(env.skills());
    let o = build(cfg, env.agent(&["skill"], &["alpha"]), &gw, vec![]).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();

    // Edit alpha, add gamma, add a skill without frontmatter.
    add_skill(&env, "alpha", "alpha", "ALPHA-V2");
    add_skill(&env, "gamma", "gamma", "GAMMA-V1");
    let broken_dir = env.skills().join("broken");
    std::fs::create_dir_all(&broken_dir).unwrap();
    std::fs::write(
        broken_dir.join("SKILL.md"),
        "# broken skill without frontmatter\n",
    )
    .unwrap();

    let report = o.skills().reload().await.unwrap();
    assert_eq!(report.loaded, vec!["alpha", "gamma"]);
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.skipped[0].0, "broken");
    assert!(
        o.skills()
            .get("gamma")
            .await
            .unwrap()
            .body
            .contains("GAMMA-V1")
    );
    assert!(o.skills().get("broken").await.is_err());

    o.agents()
        .reconfigure(vec![env.agent(&["skill"], &["alpha", "gamma"])])
        .await
        .unwrap();
    gw.push_tool_calls(
        "",
        vec![
            ("c1", "skill", json!({"id": "alpha"})),
            ("c2", "skill", json!({"id": "gamma"})),
        ],
    );
    gw.push_text("loaded v2 and gamma");
    let r = run_turn(&o, &sid, "use updated skills").await;
    assert_eq!(r.status, RunStatus::Completed);
    let h = history(&o, &sid).await;
    let tools = tool_messages(&h);
    assert!(tools[0].text.contains("ALPHA-V2"), "{}", tools[0].text);
    assert!(tools[1].text.contains("GAMMA-V1"), "{}", tools[1].text);

    // Delete gamma and broken, reload: gamma leaves the catalog.
    std::fs::remove_dir_all(env.skills().join("gamma")).unwrap();
    std::fs::remove_dir_all(&broken_dir).unwrap();
    let report = o.skills().reload().await.unwrap();
    assert_eq!(report.loaded, vec!["alpha"]);
    assert!(report.skipped.is_empty());

    gw.push_tool_calls("", vec![("c3", "skill", json!({"id": "gamma"}))]);
    gw.push_text("gamma missing");
    let r2 = run_turn(&o, &sid, "try deleted gamma").await;
    assert_eq!(r2.status, RunStatus::Completed);
    let requests = gw.requests();
    assert!(
        !requests[requests.len() - 2]
            .system
            .contains("<id>gamma</id>"),
        "a deleted skill must not appear in available_skills"
    );
    let h2 = history(&o, &sid).await;
    let last = tool_messages(&h2).last().unwrap().text.clone();
    assert!(last.contains("SKILL_NOT_FOUND"), "{last}");
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn active_run_keeps_pinned_skill_snapshot_across_reload() {
    let env = Env::new();
    add_skill(&env, "alpha", "alpha", "ALPHA-PINNED-V1");
    let gw = ScriptedGateway::new();
    let (slow, runs) = Probe::new(
        "wait_step",
        ToolEffect::ReadOnly,
        Behavior::Sleep(Duration::from_millis(250)),
    );
    gw.push_tool_calls("", vec![("c1", "wait_step", json!({"text": "hold"}))]);
    gw.push_tool_calls("", vec![("c2", "skill", json!({"id": "alpha"}))]);
    gw.push_text("done v1");
    let cfg = env.config().with_skills_dir(env.skills());
    let o = build(
        cfg,
        env.agent(&["wait_step", "skill"], &["alpha"]),
        &gw,
        vec![slow],
    )
    .await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();

    let turn = o
        .sessions()
        .submit(&alice(), &sid, "start run")
        .await
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while runs.load(Ordering::SeqCst) == 0 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "wait_step never started"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    // Change alpha and reload while the run is in flight.
    add_skill(&env, "alpha", "alpha", "ALPHA-RELOADED-V2");
    let report = o.skills().reload().await.unwrap();
    assert_eq!(report.loaded, vec!["alpha"]);

    let r1 = wait_terminal(&o, &sid, &turn.turn_id).await;
    assert_eq!(r1.status, RunStatus::Completed);
    let h1 = history(&o, &sid).await;
    let tools1 = tool_messages(&h1);
    assert!(
        tools1[1].text.contains("ALPHA-PINNED-V1"),
        "the in-flight run reads its pinned snapshot: {}",
        tools1[1].text
    );

    gw.push_tool_calls("", vec![("c3", "skill", json!({"id": "alpha"}))]);
    gw.push_text("done v2");
    let r2 = run_turn(&o, &sid, "next turn").await;
    assert_eq!(r2.status, RunStatus::Completed);
    let h2 = history(&o, &sid).await;
    let last = tool_messages(&h2).last().unwrap().text.clone();
    assert!(
        last.contains("ALPHA-RELOADED-V2"),
        "a new turn reads the reloaded catalog: {last}"
    );
    o.shutdown().await.unwrap();
}
