use super::*;
use orchestrator::{
    ArtifactRef, ArtifactRole, FamilyArtifact, FamilySnapshot, InvocationSnapshot,
    InvocationStatus, MessageRole, MessageToolCall, MessageView, RecipeProgress, RecipeStepKind,
    RecipeStepOutline, RunSnapshot, RunStatus, SessionSnapshot, Task, TaskDetail, TaskRecipeView,
    TaskSource, TaskStatus,
};

pub(super) fn task(id: &str, agent_id: &str, status: TaskStatus) -> Task {
    Task {
        id: id.into(),
        owner_id: "personal".into(),
        workspace_id: "homelab".into(),
        title: "Fixture task".into(),
        instructions: "Do the thing".into(),
        agent_id: agent_id.into(),
        source: TaskSource::Api,
        schedule_id: None,
        dedupe_key: None,
        session_id: "sess-root-1".into(),
        active_session_id: "sess-root-1".into(),
        followup_session_id: None,
        latest_turn_id: Some("turn-1".into()),
        status,
        active_subagent: None,
        active_tool: None,
        progress_summary: None,
        output_preview: None,
        references: Vec::new(),
        wait_reason: None,
        next_attempt_at: None,
        error_code: None,
        error_message: None,
        created_at: 1_760_000_000_000,
        started_at: Some(1_760_000_001_000),
        updated_at: 1_760_000_005_000,
        finished_at: Some(1_760_000_005_000),
    }
}

pub(super) fn session(id: &str, parent: Option<&str>, agent_id: &str) -> SessionSnapshot {
    SessionSnapshot {
        session_id: id.into(),
        parent_session_id: parent.map(str::to_string),
        agent_id: agent_id.into(),
        archived: false,
        state_revision: 1,
        latest_run: None,
        recent_messages: Vec::new(),
        invocations: Vec::new(),
    }
}

pub(super) fn detail(
    task: &Task,
    family: Option<FamilySnapshot>,
    artifacts: Vec<FamilyArtifact>,
) -> TaskDetail {
    TaskDetail {
        task: task.clone(),
        followups: Vec::new(),
        family,
        artifacts,
        recipe: None,
    }
}

pub(super) fn family_artifact(
    id: &str,
    name: &str,
    mime: &str,
    tool: &str,
    size: u64,
) -> FamilyArtifact {
    FamilyArtifact {
        artifact: ArtifactRef {
            id: id.into(),
            name: name.into(),
            mime_type: mime.into(),
            size_bytes: size,
            sha256: "0".repeat(64),
            role: ArtifactRole::Primary,
        },
        root_session_id: "sess-root-1".into(),
        producer_session_id: "sess-sub-1".into(),
        producer_agent_id: "media_creator".into(),
        turn_id: "turn-sub-1".into(),
        producer_invocation_id: Some(format!("inv-{id}")),
        producer_tool_name: Some(tool.into()),
        created_at: 1_760_000_002,
    }
}

#[test]
fn project_task_to_admin_job_includes_multi_kind_artifacts_and_download_urls() {
    let task = task("task-multi-1", "daily_root", TaskStatus::Completed);
    let artifacts = vec![
        family_artifact(
            "art-md-1",
            "report.md",
            "text/markdown; charset=utf-8",
            "markdown_create",
            512,
        ),
        family_artifact(
            "art-png-2",
            "diagram.png",
            "image/png",
            "image_create",
            2048,
        ),
        family_artifact(
            "art-wav-3",
            "voiceover.wav",
            "audio/wav",
            "tts_synthesize",
            8192,
        ),
    ];
    let family = FamilySnapshot {
        root: session("sess-root-1", None, "daily_root"),
        children: Vec::new(),
        children_truncated: false,
    };
    let detail = detail(&task, Some(family), artifacts);

    let projected = project_task_to_admin_job(&task, Some(&detail));
    let arr = projected["artifacts"].as_array().expect("artifacts array");
    assert_eq!(arr.len(), 3);
    assert_eq!(arr[0]["kind"], "report");
    assert_eq!(
        arr[0]["download_url"],
        "/api/admin/jobs/task-multi-1/artifacts/art-md-1"
    );
    assert_eq!(arr[1]["kind"], "image");
    assert_eq!(arr[1]["mime_type"], "image/png");
    assert_eq!(arr[2]["kind"], "audio");
    assert_eq!(arr[2]["mime_type"], "audio/wav");
    assert_eq!(projected["budget_used"]["total_artifacts"], 3);
    assert_eq!(projected["budget_used"]["report_artifacts"], 1);
    assert_eq!(projected["budget_used"]["image_artifacts"], 1);
    assert_eq!(projected["budget_used"]["audio_artifacts"], 1);
}

#[test]
fn project_task_to_admin_job_preserves_recipe_progress_without_reinterpreting_it() {
    let mut task = task(
        "recipe-task",
        "recipe_playlist_sources",
        TaskStatus::Stopped,
    );
    task.session_id = "root-session".into();
    task.active_session_id = "root-session".into();
    let recipe = TaskRecipeView {
        id: "playlist_sources".into(),
        version: 1,
        title: "Thu thập playlist vào sources".into(),
        params: serde_json::json!({"url":"https://youtube.com/playlist?list=PL1"}),
        outline: vec![RecipeStepOutline {
            title: "Lấy transcript theo lô".into(),
            kind: RecipeStepKind::Tool,
            repeat: true,
            host_tools: vec!["yt_fetch_transcript".into()],
            sub_agents: Vec::new(),
        }],
        progress: RecipeProgress {
            current_step: None,
            completed_steps: vec![],
            completed_items: Some(4),
            total_items: Some(10),
            summary: Some("Transcript 4 · đã lưu 2".into()),
            stop_reason: Some("Job budget exhausted".into()),
            failed_step: Some(0),
        },
    };
    let invocation = |id: &str, tool: &str, child: Option<&str>| InvocationSnapshot {
        invocation_id: id.into(),
        run_id: "run".into(),
        tool_call_id: format!("call-{id}"),
        tool_name: tool.into(),
        arguments: serde_json::json!({}),
        status: InvocationStatus::Completed,
        result: Some(serde_json::json!("ok")),
        child_session_id: child.map(str::to_string),
        error_code: None,
    };
    let mut root = session("root-session", None, "recipe_playlist_sources");
    root.invocations = vec![invocation(
        "root-agent-step",
        "subagent",
        Some("agent-step-session"),
    )];
    let mut child = session(
        "agent-step-session",
        Some("root-session"),
        "media_processor",
    );
    child.invocations = vec![invocation("agent-step-tool", "yt_fetch_transcript", None)];
    let family = FamilySnapshot {
        root,
        children: vec![child],
        children_truncated: false,
    };
    let mut detail = detail(&task, Some(family), Vec::new());
    detail.recipe = Some(recipe.clone());

    let projected = project_task_to_admin_job(&task, Some(&detail));
    assert_eq!(projected["recipe"], serde_json::to_value(recipe).unwrap());
    let agent_runs = projected["agent_runs"].as_array().unwrap();
    assert_eq!(agent_runs.len(), 2);
    assert_eq!(agent_runs[0]["run_kind"], "recipe");
    assert_eq!(agent_runs[1]["run_kind"], "free");
    let steps = projected["steps"].as_array().unwrap();
    assert!(steps.iter().any(|step| step["operation"] == "subagent"));
    assert!(
        steps
            .iter()
            .any(|step| step["operation"] == "yt_fetch_transcript")
    );
}

#[test]
fn project_task_to_admin_job_and_events_include_agent_messages_for_tool_calls() {
    let task = task("task-msg-1", "daily_root", TaskStatus::Completed);
    let message =
        |id: &str, sequence: u64, role: MessageRole, text: &str, calls: Vec<MessageToolCall>| {
            MessageView {
                id: id.into(),
                sequence,
                role,
                text: text.into(),
                run_id: Some("run-1".into()),
                tool_call_id: None,
                tool_calls: calls,
            }
        };
    let mut root = session("sess-root-1", None, "daily_root");
    root.state_revision = 3;
    root.latest_run = Some(RunSnapshot {
        run_id: "run-1".into(),
        turn_id: "turn-1".into(),
        attempt: 1,
        status: RunStatus::Completed,
        steps: 2,
        input_tokens: 100,
        output_tokens: 50,
        error: None,
        next_attempt_at: None,
        retry_reason: None,
    });
    root.invocations = vec![InvocationSnapshot {
        invocation_id: "inv-1".into(),
        run_id: "run-1".into(),
        tool_call_id: "call-wiki-1".into(),
        tool_name: "wiki_search".into(),
        arguments: serde_json::json!({ "query": "Rust" }),
        status: InvocationStatus::Completed,
        result: Some(serde_json::json!({ "hits": 3 })),
        child_session_id: None,
        error_code: None,
    }];
    root.recent_messages = vec![
        message(
            "msg-user-1",
            1,
            MessageRole::User,
            "Search wiki for Rust",
            Vec::new(),
        ),
        message(
            "msg-asst-1",
            2,
            MessageRole::Assistant,
            "Tôi sẽ tra cứu Wiki về Rust trước.",
            vec![MessageToolCall {
                call_id: "call-wiki-1".into(),
                name: "wiki_search".into(),
                arguments: serde_json::json!({ "query": "Rust" }),
            }],
        ),
        message(
            "msg-asst-2",
            4,
            MessageRole::Assistant,
            "Đã tìm xong tài liệu Rust.",
            Vec::new(),
        ),
    ];
    let mut artifact = family_artifact(
        "art-1",
        "rust_summary.md",
        "text/markdown",
        "wiki_search",
        2048,
    );
    artifact.producer_session_id = "sess-root-1".into();
    artifact.producer_agent_id = "daily_root".into();
    artifact.producer_invocation_id = Some("inv-1".into());
    let family = FamilySnapshot {
        root,
        children: Vec::new(),
        children_truncated: false,
    };
    let detail = detail(&task, Some(family), vec![artifact]);

    let projected = project_task_to_admin_job(&task, Some(&detail));
    let artifact = &projected["artifacts"][0];
    assert_eq!(artifact["filename"], "rust_summary.md");
    assert_eq!(artifact["media_type"], "text/markdown");
    assert_eq!(artifact["step_key"], "daily_root:1:wiki_search");
    let msgs = projected["agent_runs"][0]["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 3);
    assert_eq!(msgs[1]["role"], "assistant");
    assert_eq!(msgs[1]["text"], "Tôi sẽ tra cứu Wiki về Rust trước.");
    assert_eq!(msgs[1]["tool_call_ids"], serde_json::json!(["call-wiki-1"]));

    let step = &projected["steps"][0];
    assert_eq!(step["tool_call_id"], "call-wiki-1");
    assert!(step["invocation_id"].is_string());
    assert_eq!(
        step["assistant_message"],
        "Tôi sẽ tra cứu Wiki về Rust trước."
    );

    let events = project_task_events(&detail, 0, 100);
    let step_started = events
        .iter()
        .find(|e| e["event_type"] == "step_started")
        .expect("step_started event");
    assert_eq!(
        step_started["payload"]["assistant_message"],
        "Tôi sẽ tra cứu Wiki về Rust trước."
    );
    let run_finished = events
        .iter()
        .find(|e| e["event_type"] == "agent_run_finished")
        .expect("agent_run_finished event");
    assert_eq!(
        run_finished["payload"]["assistant_message"],
        "Đã tìm xong tài liệu Rust."
    );

    // A still-running run has no result yet, but its tool-call message is already visible.
    let mut running = detail;
    if let Some(family) = running.family.as_mut() {
        family.root.latest_run.as_mut().unwrap().status = RunStatus::Running;
    }
    let running_projected = project_task_to_admin_job(&task, Some(&running));
    assert!(running_projected["agent_runs"][0]["result"].is_null());
    assert_eq!(
        running_projected["steps"][0]["assistant_message"],
        "Tôi sẽ tra cứu Wiki về Rust trước."
    );
}
