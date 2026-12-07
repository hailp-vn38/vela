use super::tests_projection::{detail, family_artifact, session, task};
use super::*;
use orchestrator::{
    FamilySnapshot, InvocationSnapshot, InvocationStatus, RunSnapshot, RunStatus, TaskStatus,
};
use serde_json::json;

#[test]
fn project_artifact_catalog_page_maps_task_context_and_download_url() {
    let mut task = task("job-99", "daily_root", TaskStatus::Completed);
    task.title = "B200 Topology".into();
    task.instructions = "Draw NVLink 5 topology".into();
    let family = family_artifact(
        "art-1",
        "topology.svg",
        "image/svg+xml",
        "image_create",
        4096,
    );
    let entry = CatalogEntry::new(&task, admin_views::ArtifactView::new(&task.id, &family));

    let json_val = project_artifact_catalog_page(&[entry], 0, 1, 24);
    assert_eq!(json_val["total"], 1);
    assert_eq!(json_val["summary"]["total_artifacts"], 1);
    assert_eq!(json_val["summary"]["image_artifacts"], 1);
    assert_eq!(json_val["summary"]["primary_artifacts"], 1);
    assert_eq!(json_val["summary"]["total_size_bytes"], 4096);

    let item = &json_val["items"][0];
    assert_eq!(item["id"], "art-1");
    assert_eq!(item["job_id"], "job-99");
    assert_eq!(item["job_title"], "B200 Topology");
    assert_eq!(item["job_status"], "succeeded");
    assert_eq!(item["kind"], "image");
    assert_eq!(item["role"], "primary");
    assert_eq!(item["mime_type"], "image/svg+xml");
    assert_eq!(
        item["download_url"],
        "/api/admin/jobs/job-99/artifacts/art-1"
    );
}

fn run(
    id: &str,
    turn: &str,
    status: RunStatus,
    steps: u32,
    input: u64,
    output: u64,
) -> RunSnapshot {
    RunSnapshot {
        run_id: id.into(),
        turn_id: turn.into(),
        attempt: 1,
        status,
        steps,
        input_tokens: input,
        output_tokens: output,
        error: None,
        next_attempt_at: None,
        retry_reason: None,
    }
}

fn invocation(
    id: &str,
    tool: &str,
    status: InvocationStatus,
    child: Option<&str>,
) -> InvocationSnapshot {
    InvocationSnapshot {
        invocation_id: id.into(),
        run_id: "run-root".into(),
        tool_call_id: format!("call-{id}"),
        tool_name: tool.into(),
        arguments: json!({}),
        status,
        result: (status == InvocationStatus::Completed).then(|| json!("ok")),
        child_session_id: child.map(str::to_string),
        error_code: None,
    }
}

#[test]
fn project_task_events_preserves_subagent_sequence_numbers_when_root_continues() {
    let base_task = task("task-1", "daily_root", TaskStatus::Running);
    let mut child = session("child-sess", Some("root-sess"), "wiki_researcher");
    child.latest_run = Some(run(
        "run-child",
        "turn-child",
        RunStatus::Completed,
        1,
        10,
        20,
    ));
    child.invocations = vec![invocation(
        "inv-child-1",
        "wiki_search",
        InvocationStatus::Completed,
        None,
    )];

    // Snapshot 1: root is awaiting its `subagent` tool call.
    let mut root = session("root-sess", None, "daily_root");
    root.latest_run = Some(run("run-root", "turn-1", RunStatus::Running, 1, 15, 10));
    root.invocations = vec![invocation(
        "inv-root-1",
        "subagent",
        InvocationStatus::Running,
        Some("child-sess"),
    )];
    let first = detail(
        &base_task,
        Some(FamilySnapshot {
            root,
            children: vec![child.clone()],
            children_truncated: false,
        }),
        Vec::new(),
    );
    let events_1 = project_task_events(&first, 0, 100);
    assert!(!events_1.is_empty());

    // Snapshot 2: the subagent finished and the root went on to call `markdown_create`.
    let mut completed_task = base_task;
    completed_task.status = TaskStatus::Completed;
    let mut root = session("root-sess", None, "daily_root");
    root.state_revision = 2;
    root.latest_run = Some(run("run-root", "turn-1", RunStatus::Completed, 2, 30, 25));
    root.invocations = vec![
        invocation(
            "inv-root-1",
            "subagent",
            InvocationStatus::Completed,
            Some("child-sess"),
        ),
        invocation(
            "inv-root-2",
            "markdown_create",
            InvocationStatus::Completed,
            None,
        ),
    ];
    let second = detail(
        &completed_task,
        Some(FamilySnapshot {
            root,
            children: vec![child],
            children_truncated: false,
        }),
        Vec::new(),
    );
    let events_2 = project_task_events(&second, 0, 100);
    assert!(events_2.len() > events_1.len());
    // Events already shown keep their sequence and content.
    assert_eq!(&events_2[..events_1.len()], &events_1[..]);
}
