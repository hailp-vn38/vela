//! Task and reminder tools (ticket 19): catalog, agent self-registration, `call_raw`.
use orchestrator::test_support::ScriptedGateway;
use orchestrator::{
    AgentDefinition, AgentMode, CreateTask, ErrorCode, ModelRole, Orchestrator, OrchestratorConfig,
    ScopeFilter, TaskFilter, TaskScope, TaskSource, TaskStatus,
};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

/// Names the server and ticket 21 rely on; keep in step with `task::tools::definitions`.
const CATALOG: [&str; 10] = [
    "task_create",
    "task_followup",
    "task_list",
    "task_detail",
    "task_cancel",
    "task_delete",
    "reminder_create",
    "reminder_list",
    "reminder_complete",
    "reminder_delete",
];

async fn build(
    dir: &std::path::Path,
    gw: &Arc<ScriptedGateway>,
    root_tools: &[&str],
) -> Orchestrator {
    let mut cfg = OrchestratorConfig::new(dir.join("store"));
    cfg.runtime.supervisor_sweep = Duration::from_millis(50);
    cfg.runtime.shutdown_grace = Duration::from_secs(5);
    Orchestrator::builder(cfg)
        .gateway(gw.clone())
        .agents(vec![
            AgentDefinition::new("root", "fake", "m")
                .with_mode(AgentMode::Primary)
                .with_description("main agent")
                .with_allowed_tools(root_tools.iter().copied()),
            AgentDefinition::new("worker", "fake", "m").with_mode(AgentMode::All),
            AgentDefinition::new("sub", "fake", "m").with_mode(AgentMode::Subagent),
        ])
        .build()
        .await
        .unwrap()
}

#[test]
fn definitions_list_matches_catalog_names() {
    let names: Vec<String> = orchestrator::task::tools::definitions(&[])
        .into_iter()
        .map(|s| s.name)
        .collect();
    assert_eq!(names, CATALOG);
}

#[tokio::test]
async fn task_create_enum_excludes_all_mode_agents() {
    let dir = tempfile::tempdir().unwrap();
    let o = build(dir.path(), &ScriptedGateway::new(), &[]).await;
    let tools = o.task_tools();
    for spec in tools
        .definitions()
        .iter()
        .filter(|s| s.name == "task_create" || s.name == "reminder_create")
    {
        assert_eq!(
            spec.parameters["properties"]["target_agent"]["enum"],
            json!(["root"]),
            "{}",
            spec.name
        );
    }
    let err = tools
        .call_raw(
            &TaskScope::default(),
            "task_create",
            json!({"title": "t", "prompt": "p", "target_agent": "worker"}),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::InvalidInput);
    let err = tools
        .call_raw(
            &TaskScope::default(),
            "reminder_create",
            json!({"title": "t", "delay_seconds": 5, "target_agent": "worker"}),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::InvalidInput);
}

#[tokio::test]
async fn call_raw_task_create_respects_scope() {
    let dir = tempfile::tempdir().unwrap();
    let gw = ScriptedGateway::new();
    gw.push_text("ok");
    let o = build(dir.path(), &gw, &[]).await;
    let tools = o.task_tools();
    let dev = TaskScope::new("device:1", "agent:1");
    let other = TaskScope::new("device:2", "agent:1");
    let out = tools
        .call_raw(&dev, "task_create", json!({"title": "t", "prompt": "p"}))
        .await
        .unwrap();
    let id = out["task_id"].as_str().unwrap().to_owned();

    let own = tools.call_raw(&dev, "task_list", json!({})).await.unwrap();
    assert_eq!(own["count"], 1);
    let theirs = tools
        .call_raw(&other, "task_list", json!({}))
        .await
        .unwrap();
    assert_eq!(theirs["count"], 0);
    let err = tools
        .call_raw(&other, "task_detail", json!({"task_id": id}))
        .await
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::NotFound);
    let detail = tools
        .call_raw(&dev, "task_detail", json!({"task_id": id}))
        .await
        .unwrap();
    assert_eq!(detail["task"]["owner_id"], "device:1");
    let err = tools.call_raw(&dev, "nope", json!({})).await.unwrap_err();
    assert_eq!(err.code(), ErrorCode::InvalidInput);
}

#[tokio::test]
async fn related_wiki_links_maps_to_references() {
    let dir = tempfile::tempdir().unwrap();
    let gw = ScriptedGateway::new();
    gw.push_text("ok");
    let o = build(dir.path(), &gw, &[]).await;
    let scope = TaskScope::default();
    let out = o
        .task_tools()
        .call_raw(
            &scope,
            "task_create",
            json!({"title": "t", "prompt": "p", "related_wiki_links": ["[[A]]", " ", "[[B]]"]}),
        )
        .await
        .unwrap();
    let task = o
        .tasks()
        .get(
            out["task_id"].as_str().unwrap(),
            &ScopeFilter::Of(scope.clone()),
        )
        .await
        .unwrap();
    assert_eq!(task.references, vec!["[[A]]", "[[B]]"]);

    let rem = o
        .task_tools()
        .call_raw(
            &scope,
            "reminder_create",
            json!({"title": "r", "delay_seconds": 60, "related_wiki_links": ["[[C]]"]}),
        )
        .await
        .unwrap();
    assert_eq!(rem["related_wiki_links"], json!(["[[C]]"]));
}

#[tokio::test]
async fn reminder_tools_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let o = build(dir.path(), &ScriptedGateway::new(), &[]).await;
    let tools = o.task_tools();
    let scope = TaskScope::default();
    let made = tools
        .call_raw(
            &scope,
            "reminder_create",
            json!({"title": "water", "delay_seconds": 3600}),
        )
        .await
        .unwrap();
    let id = made["reminder_id"].as_str().unwrap().to_owned();
    assert_eq!(made["status"], "pending");
    assert_eq!(
        tools
            .call_raw(&scope, "reminder_list", json!({}))
            .await
            .unwrap()["count"],
        1
    );
    let done = tools
        .call_raw(
            &scope,
            "reminder_complete",
            json!({"reminder_id": id, "resolution_note": "ok"}),
        )
        .await
        .unwrap();
    assert_eq!(done["status"], "completed");
    assert_eq!(
        tools
            .call_raw(&scope, "reminder_list", json!({}))
            .await
            .unwrap()["count"],
        0
    );
    assert_eq!(
        tools
            .call_raw(&scope, "reminder_list", json!({"status": "completed"}))
            .await
            .unwrap()["count"],
        1
    );
    tools
        .call_raw(&scope, "reminder_delete", json!({"reminder_id": id}))
        .await
        .unwrap();
    assert_eq!(
        tools
            .call_raw(&scope, "reminder_list", json!({"status": "all"}))
            .await
            .unwrap()["count"],
        0
    );
}

#[tokio::test]
async fn agent_with_task_tool_gets_it_without_host_registration() {
    let dir = tempfile::tempdir().unwrap();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("c1", "task_list", json!({}))]);
    gw.push_text("done");
    let o = build(dir.path(), &gw, &["task_list"]).await;
    let task = o
        .tasks()
        .create(CreateTask::new("t", "list my tasks"))
        .await
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let t = o.tasks().get(&task.id, &ScopeFilter::Any).await.unwrap();
        if t.status == TaskStatus::Completed {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "stuck at {t:?}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let requests = gw.agent_requests();
    let names: Vec<&str> = requests[0].tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["task_list"]);
    let result = requests[1]
        .messages
        .iter()
        .find(|m| m.role == ModelRole::Tool)
        .expect("tool result");
    assert!(result.text.contains("\"count\""), "{}", result.text);
}

#[tokio::test]
async fn call_raw_task_create_uses_the_source_set_by_the_host() {
    let dir = tempfile::tempdir().unwrap();
    let gw = ScriptedGateway::new();
    gw.push_text("ok");
    gw.push_text("ok");
    let o = build(dir.path(), &gw, &[]).await;
    let scope = TaskScope::new("owner", "workspace");
    let args = json!({"title": "t", "prompt": "p"});
    for (tools, want) in [
        (o.task_tools(), TaskSource::Api),
        (
            o.task_tools().with_source(TaskSource::Voice),
            TaskSource::Voice,
        ),
    ] {
        let out = tools
            .call_raw(&scope, "task_create", args.clone())
            .await
            .unwrap();
        let task = o
            .tasks()
            .get(out["task_id"].as_str().unwrap(), &ScopeFilter::Any)
            .await
            .unwrap();
        assert_eq!(task.source, want);
    }
}

#[tokio::test]
async fn agent_created_task_inherits_the_source_of_its_task() {
    let dir = tempfile::tempdir().unwrap();
    let gw = ScriptedGateway::new();
    let args = json!({"title": "child", "prompt": "p", "target_agent": "root"});
    gw.push_tool_calls("", vec![("c1", "task_create", args)]);
    gw.push_text("done");
    gw.push_text("done");
    let o = build(dir.path(), &gw, &["task_create"]).await;
    let mut req = CreateTask::new("parent", "make a child task");
    req.source = TaskSource::Schedule;
    o.tasks().create(req).await.unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let child = loop {
        let page = o.tasks().list(&TaskFilter::default()).await.unwrap();
        if let Some(t) = page.items.into_iter().find(|t| t.title == "child") {
            break t;
        }
        assert!(tokio::time::Instant::now() < deadline, "no child task");
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert_eq!(child.source, TaskSource::Schedule);
}
