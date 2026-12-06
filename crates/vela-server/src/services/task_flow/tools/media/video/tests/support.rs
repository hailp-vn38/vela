//! Scripted backend and journal-seeding helpers for the durable `video_create` tests.

use super::*;

pub(super) struct DurablePhase4Backend {
    pub(super) submit_calls: Arc<std::sync::atomic::AtomicUsize>,
    pub(super) resume_calls: Arc<std::sync::atomic::AtomicUsize>,
    pub(super) download_calls: Arc<std::sync::atomic::AtomicUsize>,
    pub(super) reconcile_mode: SubmittingReconciliation,
    pub(super) seen_resume_batch_index: Arc<Mutex<Vec<u32>>>,
    pub(super) seen_resume_batch_paths: Arc<Mutex<Vec<Option<String>>>>,
    pub(super) seen_submit_remote_session_ids: Arc<Mutex<Vec<Option<String>>>>,
    pub(super) resume_transient_failures: Arc<std::sync::atomic::AtomicUsize>,
}

impl DurablePhase4Backend {
    pub(super) fn new(reconcile_mode: SubmittingReconciliation) -> Self {
        Self {
            submit_calls: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            resume_calls: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            download_calls: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            reconcile_mode,
            seen_resume_batch_index: Arc::new(Mutex::new(Vec::new())),
            seen_resume_batch_paths: Arc::new(Mutex::new(Vec::new())),
            seen_submit_remote_session_ids: Arc::new(Mutex::new(Vec::new())),
            resume_transient_failures: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        }
    }

    pub(super) fn make_payload(req: &VideoGenerationRequest, dur: u32) -> GeneratedVideoPayload {
        let (width, height) = req.effective_dimensions();
        let bytes = encode_minimal_mp4(&req.prompt, width, height, dur);
        GeneratedVideoPayload {
            filename: req.filename.clone(),
            mime_type: "video/mp4".to_string(),
            bytes: bytes.clone(),
            width,
            height,
            duration_secs: dur,
            provider: "muse".to_string(),
            clips: vec![GeneratedVideoClip {
                filename: req.filename.clone(),
                mime_type: "video/mp4".to_string(),
                bytes,
                width,
                height,
                duration_secs: dur,
            }],
            provider_message: None,
        }
    }
}

#[async_trait::async_trait]
impl VideoGeneratorBackend for DurablePhase4Backend {
    async fn generate_video(
        &self,
        req: &VideoGenerationRequest,
        ctx: &MediaCallContext,
    ) -> Result<GeneratedVideoPayload, MediaBackendError> {
        self.submit_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.seen_submit_remote_session_ids.lock().unwrap().push(
            ctx.operation
                .as_ref()
                .and_then(|op| op.remote_session_id.clone()),
        );
        Ok(Self::make_payload(req, req.duration_secs.max(5)))
    }

    async fn reconcile_submitting(
        &self,
        _req: &VideoGenerationRequest,
        _op: &orchestrator_agent_rs::ToolOperation,
        _ctx: &MediaCallContext,
    ) -> SubmittingReconciliation {
        self.reconcile_mode
    }

    async fn resume_video(
        &self,
        req: &VideoGenerationRequest,
        op: &orchestrator_agent_rs::ToolOperation,
        _ctx: &MediaCallContext,
    ) -> Result<GeneratedVideoPayload, MediaBackendError> {
        self.resume_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.seen_resume_batch_index
            .lock()
            .unwrap()
            .push(op.batch_index);
        self.seen_resume_batch_paths
            .lock()
            .unwrap()
            .push(op.batch_paths_json.clone());
        let failing = self
            .resume_transient_failures
            .fetch_update(
                std::sync::atomic::Ordering::SeqCst,
                std::sync::atomic::Ordering::SeqCst,
                |left| left.checked_sub(1),
            )
            .is_ok();
        if failing {
            return Err(MediaBackendError::new(
                "PROVIDER_UNAVAILABLE",
                "the pinned account is cooling down",
                true,
            ));
        }
        Ok(Self::make_payload(req, req.duration_secs.max(5)))
    }

    async fn download_video(
        &self,
        req: &VideoGenerationRequest,
        _op: &orchestrator_agent_rs::ToolOperation,
        _ctx: &MediaCallContext,
    ) -> Result<GeneratedVideoPayload, MediaBackendError> {
        self.download_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(Self::make_payload(req, req.duration_secs.max(5)))
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn seed_crashed_video_invocation(
    store_dir: &std::path::Path,
    prompt_path: &std::path::Path,
    vid_tool: Arc<dyn HostTool>,
    op_status: &str,
    user_turns_before: Option<i64>,
    remote_session_id: Option<&str>,
    batch_index: i64,
    batch_paths_json: Option<&str>,
    result_json: Option<&str>,
) -> String {
    use orchestrator_agent_rs::test_support::ScriptedGateway;
    use orchestrator_agent_rs::{
        AgentDefinition, AgentMode, CallerContext, LlmBackend, LlmConfig, LlmProviderConfig,
        Orchestrator, OrchestratorConfig, ProviderAuth, SecretString,
    };
    use sqlx::{Connection, SqliteConnection};
    use std::time::Duration;

    let gw = ScriptedGateway::new();
    let agent = AgentDefinition::new("media_agent", "test", "gpt-test")
        .with_mode(AgentMode::Primary)
        .with_description("Media creator")
        .with_prompt_path(prompt_path)
        .with_allowed_tools(["video_create"])
        .with_steps(4);
    let llm_cfg = LlmConfig {
        providers: vec![LlmProviderConfig {
            id: "test".to_string(),
            backend: LlmBackend::OpenAiCompatible,
            endpoint: Some("http://127.0.0.1:9".to_string()),
            auth: ProviderAuth::ApiKey(SecretString::new("test-key")),
            limits: orchestrator_agent_rs::RequestLimits::uniform(Duration::from_secs(10)),
        }],
    };
    let orch = Orchestrator::builder(OrchestratorConfig::new(llm_cfg, vec![agent], store_dir))
        .with_gateway(gw.clone())
        .register_tool(vid_tool)
        .build()
        .await
        .unwrap();
    let caller = CallerContext::new("owner1", "ws1");
    let session_id = orch.create_session(&caller, "media_agent").await.unwrap();
    gw.push_text("bootstrap");
    let boot = orch
        .submit(&caller, &session_id, "bootstrap".to_string())
        .await
        .unwrap();
    for _ in 0..100 {
        let r = orch
            .result(&caller, &session_id, &boot.turn_id)
            .await
            .unwrap();
        if r.status.is_terminal() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    orch.shutdown().await.unwrap();

    let db_path = store_dir.join("orchestrator.db");
    let mut conn = SqliteConnection::connect(&format!("sqlite://{}", db_path.display()))
        .await
        .unwrap();
    let fp: String = sqlx::query_scalar(
        "SELECT provider_config_fingerprint FROM agent_runs WHERE session_id = ?1 LIMIT 1",
    )
    .bind(&session_id)
    .fetch_one(&mut conn)
    .await
    .unwrap();
    sqlx::query("UPDATE agent_runs SET final_message_id = NULL WHERE session_id = ?1")
        .bind(&session_id)
        .execute(&mut conn)
        .await
        .unwrap();
    sqlx::query("DELETE FROM messages WHERE session_id = ?1")
        .bind(&session_id)
        .execute(&mut conn)
        .await
        .unwrap();
    sqlx::query(
        "DELETE FROM llm_attempts WHERE run_id IN (SELECT id FROM agent_runs WHERE session_id = ?1)",
    )
    .bind(&session_id)
    .execute(&mut conn)
    .await
    .unwrap();
    sqlx::query("DELETE FROM agent_runs WHERE session_id = ?1")
        .bind(&session_id)
        .execute(&mut conn)
        .await
        .unwrap();

    sqlx::query(
        "INSERT INTO messages(id, session_id, sequence, role, content_json) \
         VALUES('msg-u1', ?1, 1, 'user', '{\"text\":\"make video\"}')",
    )
    .bind(&session_id)
    .execute(&mut conn)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO agent_runs(id, session_id, agent_id, turn_id, resume_attempt, \
         provider_id, model_id, provider_config_fingerprint, status, steps) \
         VALUES('run-crash-0', ?1, 'media_agent', 'turn-crash', 0, 'test', 'gpt-test', ?2, 'running', 1)",
    )
    .bind(&session_id)
    .bind(&fp)
    .execute(&mut conn)
    .await
    .unwrap();
    let args_json = json!({
        "filename": "durable.mp4",
        "prompt": "durable test scene",
        "duration_secs": 10
    })
    .to_string();
    let msg_a_json = json!({
        "text": "",
        "tool_calls": [{
            "id": "call-vid-1",
            "name": "video_create",
            "arguments": {
                "filename": "durable.mp4",
                "prompt": "durable test scene",
                "duration_secs": 10
            }
        }]
    })
    .to_string();
    sqlx::query(
        "INSERT INTO messages(id, session_id, sequence, role, content_json, run_id) \
         VALUES('msg-a1', ?1, 2, 'assistant', ?2, 'run-crash-0')",
    )
    .bind(&session_id)
    .bind(&msg_a_json)
    .execute(&mut conn)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO tool_invocations(id, session_id, run_id, tool_call_id, assistant_message_id, \
         tool_name, arguments_json, status, started_at) \
         VALUES('inv-vid-1', ?1, 'run-crash-0', 'call-vid-1', 'msg-a1', 'video_create', ?2, 'running', unixepoch())",
    )
    .bind(&session_id)
    .bind(&args_json)
    .execute(&mut conn)
    .await
    .unwrap();
    sqlx::query("UPDATE sessions SET next_sequence = 3 WHERE id = ?1")
        .bind(&session_id)
        .execute(&mut conn)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO tool_operations(id, invocation_id, provider_ref, remote_session_id, \
         continuation_key, batch_index, batch_paths_json, user_turns_before, status, result_json, deadline_at) \
         VALUES('op-vid-1', 'inv-vid-1', 'muse', ?1, ?2, ?3, ?4, ?5, ?6, ?7, 9999999999)",
    )
    .bind(remote_session_id)
    .bind(&session_id)
    .bind(batch_index)
    .bind(batch_paths_json)
    .bind(user_turns_before)
    .bind(op_status)
    .bind(result_json)
    .execute(&mut conn)
    .await
    .unwrap();

    session_id
}

pub(super) async fn reopen_and_wait_turn(
    store_dir: &std::path::Path,
    prompt_path: &std::path::Path,
    vid_tool: Arc<dyn HostTool>,
    session_id: &str,
) -> (
    orchestrator_agent_rs::Orchestrator,
    orchestrator_agent_rs::AgentResult,
    Vec<orchestrator_agent_rs::ArtifactRef>,
) {
    use orchestrator_agent_rs::test_support::ScriptedGateway;
    use orchestrator_agent_rs::{
        AgentDefinition, AgentMode, CallerContext, LlmBackend, LlmConfig, LlmProviderConfig,
        Orchestrator, OrchestratorConfig, PageRequest, ProviderAuth, RunStatus, SecretString,
    };
    use std::time::Duration;

    let gw = ScriptedGateway::new();
    gw.push_text("recovered and completed");
    let agent = AgentDefinition::new("media_agent", "test", "gpt-test")
        .with_mode(AgentMode::Primary)
        .with_description("Media creator")
        .with_prompt_path(prompt_path)
        .with_allowed_tools(["video_create"])
        .with_steps(4);
    let llm_cfg = LlmConfig {
        providers: vec![LlmProviderConfig {
            id: "test".to_string(),
            backend: LlmBackend::OpenAiCompatible,
            endpoint: Some("http://127.0.0.1:9".to_string()),
            auth: ProviderAuth::ApiKey(SecretString::new("test-key")),
            limits: orchestrator_agent_rs::RequestLimits::uniform(Duration::from_secs(10)),
        }],
    };
    let orch = Orchestrator::builder(OrchestratorConfig::new(llm_cfg, vec![agent], store_dir))
        .with_gateway(gw)
        .register_tool(vid_tool)
        .build()
        .await
        .unwrap();
    let caller = CallerContext::new("owner1", "ws1");
    let mut final_res = None;
    for _ in 0..100 {
        let r = orch
            .result(&caller, session_id, "turn-crash")
            .await
            .unwrap();
        if r.status != RunStatus::Running {
            final_res = Some(r);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let res = final_res.expect("turn-crash settled");
    let arts = orch
        .list_artifacts(&caller, session_id, "turn-crash", PageRequest::first(20))
        .await
        .unwrap()
        .items;
    (orch, res, arts)
}
