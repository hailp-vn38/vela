//! Unified Background Task, Followup, Schedule/Reminder & Karpathy LLM Wiki Dual-Flow service
//! powered by the workspace crates `orchestrator` and `wiki`.

pub(crate) mod admin_views;
pub mod agent_settings;
pub(crate) mod artifact_kind;
pub(crate) mod autoflow;
pub mod charts;
pub(crate) mod default_prompts;
mod fetch_rendered;
pub(crate) mod media_links;
pub(crate) use media_links::normalize_media_markdown_links;
mod memory_tools;
pub(crate) mod model_gateway;
pub(crate) mod muse_task;
mod projections;
mod recipe_agents;
mod recipe_start;
mod recipes;
pub(crate) mod tools;
#[cfg(test)]
pub(crate) use recipes::{
    PLAYLIST_COMPLETION_TOOL, PLAYLIST_DOMAIN_SELECTOR, PlaylistSourcesRecipe,
    TopicSelectionCompletionTool,
};
pub mod skills;
pub(crate) mod source_analysis;
mod voice;
pub(crate) mod wiki_agents;
pub(crate) use source_analysis::collection_ledger;
pub(crate) use source_analysis::submit_wiki_source_analysis;
mod workspace_seed;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_media;
#[cfg(test)]
mod tests_memory;
#[cfg(test)]
mod tests_projection;
#[cfg(test)]
mod tests_projection_events;
#[cfg(test)]
mod tests_providers;
#[cfg(test)]
mod tests_recipe_start;

#[cfg(test)]
pub(crate) use agent_settings::validate_agent_overrides;
pub use agent_settings::{
    AGENT_SPECS, AgentConfigOverride, AgentSpec, CUSTOM_DAILY_SUBAGENT_TOOLS,
    CUSTOM_WIKI_SUBAGENT_TOOLS, CatalogMediaBackend, CreateCustomSubagentInput,
    DEFAULT_ORCHESTRATOR_PROVIDER_REF, DEFAULT_USER_ROOT_AGENT_ID, PersistedBackgroundSettings,
    ResolvedLlmProvider, SubagentMutationError, WIKI_AUTOFLOW_ROOT_AGENT_ID,
    create_custom_subagent, custom_subagent_flow_policy, default_orchestrator_provider,
    delete_custom_subagent, find_agent_spec, find_tool_owner_spec, is_user_routable_root_agent,
    load_persisted_settings, normalize_user_target_agent, project_agents_json_with_skills,
    required_job_skills, resolve_llm_provider_catalog, save_persisted_settings,
    sync_orchestrator_from_state, valid_custom_subagent_id, validate_agent_overrides_with_skills,
    validate_settings_change, write_agent_prompts, write_agent_prompts_with_skills_dir,
};
#[cfg(test)]
pub(crate) use agent_settings::{build_agent_definitions, project_agents_json};
pub(crate) use agent_settings::{
    build_agent_definitions_with_skills, install_server_media_runtime,
};
pub use charts::{ChartDocument, ChartError, chart_host_tools, read_chart_json_for_admin};
pub use memory_tools::TaskMemoryAccess;
pub(crate) use projections::{CatalogEntry, project_artifact_catalog_page};
pub use projections::{
    SessionRuns, apply_session_runs_to_events, apply_session_runs_to_job, load_session_runs,
    project_task_events, project_task_to_admin_job,
};
pub use voice::{TASK_SUITE_TOOL_NAMES, VoiceTaskSubmit, is_task_suite_tool_name, voice_rejection};
pub use workspace_seed::{
    BUILTIN_SKILLS, DAILY_SYNTHESIS_STAGING_SKILL, DAILY_TASK_REMINDER_SKILL, TRADING_CHART_SKILL,
    WEB_FETCH_POLICY_SKILL, WIKI_INGEST_SKILL, WIKI_LINT_SKILL, WIKI_QUERY_SKILL,
    WIKI_TAXONOMY_SKILL,
};

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use orchestrator::{HostTool, Orchestrator, OrchestratorConfig, OrchestratorError};
use thiserror::Error;
use tokio::sync::Notify;

use crate::config::{AppConfig, OrchestratorSectionConfig, WikiSectionConfig};
pub(crate) use model_gateway::ServerModelGateway;
use workspace_seed::{ensure_builtin_skills, ensure_prompts_and_skills};

/// Context for the agents of the wiki flow: only these may write.
const DEFAULT_ROOT_AGENT: &str = "daily_root";

#[derive(Debug, Error)]
pub enum TaskFlowError {
    #[error("wiki error: {0}")]
    Wiki(#[from] ::wiki::WikiError),
    #[error("orchestrator error: {0}")]
    Orchestrator(#[from] OrchestratorError),
    #[error("task flow configuration error: {0}")]
    Config(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

impl TaskFlowError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Config(_) => "config_error",
            Self::Wiki(_) => "knowledge_unavailable",
            Self::Orchestrator(err) => err.code().as_str(),
            Self::Io(_) => "io_error",
        }
    }
}

/// A recipe parameter error is reported as `validation_path=<path>: <message>`.
/// Returns `(path, message)` for that encoding.
pub(crate) fn recipe_validation_error(error: &OrchestratorError) -> Option<(&str, &str)> {
    error
        .message()
        .strip_prefix("validation_path=")?
        .split_once(": ")
}

/// Live Wiki domain catalog: the sub-directories of `sources/`.
fn wiki_domain_options(vault_dir: &std::path::Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(vault_dir.join("sources")) else {
        return Vec::new();
    };
    let mut domains = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| !name.starts_with('.'))
        .collect::<Vec<_>>();
    domains.sort();
    domains
}

#[derive(Clone)]
pub struct TaskFlowRuntime {
    pub orchestrator: Option<Arc<Orchestrator>>,
    pub(crate) model_gateway: Option<Arc<ServerModelGateway>>,
    pub autoflow_notify: Arc<Notify>,
    pub(crate) autoflow: Option<autoflow::AutoFlowHandle>,
}

/// Usage and health observers the orchestrator's LLM calls report to.
pub(crate) struct LlmObservers {
    pub usage_ledger: Option<Arc<crate::services::llm_usage::LlmUsageLedger>>,
    pub health_observer: Option<Arc<dyn crate::providers::llm::metered::LlmOutcomeObserver>>,
    pub provider_build_context: Arc<crate::providers::ProviderBuildContext>,
}

#[cfg(test)]
impl Default for LlmObservers {
    fn default() -> Self {
        Self {
            usage_ledger: None,
            health_observer: None,
            provider_build_context: Arc::new(crate::providers::ProviderBuildContext::isolated()),
        }
    }
}

/// Builds the `Orchestrator` from [`AppConfig`]. `wiki` is the shared vault handle; when the
/// orchestrator is enabled it must be available.
pub(crate) async fn init_from_app_config_with_catalog_and_observers(
    config: &AppConfig,
    catalog: &[ResolvedLlmProvider],
    memory: TaskMemoryAccess,
    observers: LlmObservers,
    wiki: Option<::wiki::Wiki>,
) -> Result<TaskFlowRuntime, TaskFlowError> {
    let autoflow_notify = Arc::new(Notify::new());
    if !config.orchestrator.enabled {
        if let Some(skills_dir) = config.orchestrator.skills_dir.as_deref() {
            ensure_builtin_skills(skills_dir)?;
        }
        return Ok(TaskFlowRuntime {
            orchestrator: None,
            model_gateway: None,
            autoflow_notify,
            autoflow: None,
        });
    }
    let wiki = wiki.ok_or_else(|| TaskFlowError::Config("wiki vault is unavailable".into()))?;
    let (orchestrator, gateway, autoflow) = init_orchestrator(
        Arc::clone(&autoflow_notify),
        &config.orchestrator,
        &config.wiki,
        wiki,
        catalog,
        memory,
        observers,
    )
    .await?;
    Ok(TaskFlowRuntime {
        orchestrator: Some(orchestrator),
        model_gateway: Some(gateway),
        autoflow_notify,
        autoflow,
    })
}

async fn init_orchestrator(
    autoflow_notify: Arc<Notify>,
    cfg: &OrchestratorSectionConfig,
    wiki_cfg: &WikiSectionConfig,
    wiki: ::wiki::Wiki,
    catalog: &[ResolvedLlmProvider],
    memory: TaskMemoryAccess,
    observers: LlmObservers,
) -> Result<
    (
        Arc<Orchestrator>,
        Arc<ServerModelGateway>,
        Option<autoflow::AutoFlowHandle>,
    ),
    TaskFlowError,
> {
    let LlmObservers {
        usage_ledger,
        health_observer,
        provider_build_context,
    } = observers;
    std::fs::create_dir_all(&cfg.store_dir)?;
    std::fs::create_dir_all(&cfg.reports_dir)?;
    std::fs::create_dir_all(&cfg.work_dir)?;

    ensure_prompts_and_skills(&cfg.prompts_dir, cfg.skills_dir.as_deref())?;

    let read_budget = ::wiki::ReadBudget::for_context_limit(cfg.context_limit_tokens);
    let media_backend = Arc::new(CatalogMediaBackend::new_with_context(
        &cfg.store_dir,
        catalog.to_vec(),
        Arc::clone(&provider_build_context),
    ));

    let vault_dir = wiki_cfg.vault_dir.clone();
    let playlist_recipe = Arc::new(recipes::PlaylistSourcesRecipe::with_domain_source(
        Arc::new(move || wiki_domain_options(&vault_dir)),
    ));

    let persisted = load_persisted_settings(&cfg.store_dir).unwrap_or_default();
    let _ = write_agent_prompts_with_skills_dir(
        &cfg.prompts_dir,
        &persisted,
        cfg.skills_dir.as_deref(),
    );
    let skills = skills::catalog_snapshot(cfg.skills_dir.as_deref()).await;
    let mut agents = build_agent_definitions_with_skills(cfg, &persisted, catalog, &skills);
    agents.push(recipe_agents::playlist_selector_agent(&agents)?);

    let mut host_tools: Vec<Arc<dyn HostTool>> = tools::wiki::wiki_host_tools(
        wiki.clone(),
        wiki_agents::WIKI_WRITER_AGENTS,
        cfg.context_limit_tokens,
    );
    let shared = autoflow::Shared::new(autoflow_notify);
    let ledger = memory
        .database
        .as_ref()
        .map(|database| autoflow::ledger::CollectionLedger::new(database.pool().clone()));
    if let Some(ledger) = ledger.clone() {
        let saved = Arc::clone(&shared);
        let on_source_saved: tools::sources::OnSourceSaved =
            Arc::new(move |path| saved.source_saved(path));
        host_tools.extend(tools::sources::collection_host_tools(
            cfg,
            wiki.clone(),
            ledger,
            on_source_saved,
        ));
    }
    host_tools.extend(tools::media::server_media_host_tools(
        &media_backend,
        &cfg.reports_dir,
    ));
    let html_workspace = Arc::new(tools::HtmlWorkspace::new(cfg.work_dir.join("html")));
    host_tools.extend(tools::web_host_tools(Arc::clone(&html_workspace)));
    host_tools.extend(tools::report_host_tools(cfg.reports_dir.clone()));
    host_tools.push(Arc::new(fetch_rendered::FetchRenderedHtmlTool::new(
        crate::browser::shared(),
        html_workspace,
    )));
    host_tools.extend(chart_host_tools(&wiki_cfg.vault_dir));
    host_tools.extend(memory.host_tools());
    let recipe_start_orchestrator = Arc::new(OnceLock::new());
    host_tools.push(Arc::new(recipe_start::TaskRecipeStartTool::new(
        vec![playlist_recipe.clone() as Arc<dyn orchestrator::TaskRecipe>],
        recipe_start_orchestrator.clone(),
    )));
    host_tools.push(Arc::new(recipes::TopicSelectionCompletionTool));

    let mut orch_cfg = OrchestratorConfig::new(&cfg.store_dir);
    if let Some(ref skills_dir) = cfg.skills_dir {
        orch_cfg = orch_cfg.with_skills_dir(skills_dir);
    }
    orch_cfg.default_root_agent = Some(DEFAULT_ROOT_AGENT.to_owned());
    orch_cfg.default_timezone = cfg.default_timezone.clone();
    orch_cfg.scheduler_tick = Duration::from_secs(5);
    orch_cfg.runtime.snapshot_refresh = Duration::from_secs(1);
    orch_cfg.runtime.context_limit_tokens = cfg.context_limit_tokens;
    orch_cfg.runtime.compaction_threshold_percent = 85;
    orch_cfg.runtime.compaction_keep_recent = 6;
    orch_cfg.runtime.event_capacity = 2048;
    orch_cfg.runtime.tool_output_cap_bytes = (read_budget.max_window_chars * 3 / 2).max(24 * 1024);
    orch_cfg.runtime.max_concurrent_root_runs = cfg.max_concurrent_root_runs;

    host_tools.push(Arc::new(muse_task::MuseTaskTool::new(
        media_backend,
        orch_cfg.runtime.artifact_max_bytes,
        orch_cfg.runtime.tool_output_cap_bytes,
    )));

    let gateway = Arc::new(ServerModelGateway::new(
        catalog,
        &provider_build_context,
        usage_ledger,
        health_observer,
    ));
    let orchestrator = Arc::new(
        Orchestrator::builder(orch_cfg)
            .gateway(gateway.clone())
            .agents(agents)
            .host_tools(host_tools)
            .recipes(vec![playlist_recipe as Arc<dyn orchestrator::TaskRecipe>])
            .build()
            .await?,
    );
    let _ = recipe_start_orchestrator.set(orchestrator.clone());
    if let Ok(ops) = orchestrator.operations().list().await {
        crate::providers::llm::gateway::muse::pool::restore_job_sessions_from_operations(&ops)
            .await;
    }

    spawn_job_session_reaper(&orchestrator, Arc::clone(&provider_build_context));
    let autoflow = ledger.map(|ledger| {
        autoflow::AutoFlow {
            orchestrator: Arc::clone(&orchestrator),
            wiki,
            ledger,
            shared,
            vault_dir: wiki_cfg.vault_dir.clone(),
            watch_sources: true,
        }
        .spawn()
    });
    muse_task::closer::SubagentMuseCloser::spawn_with_context(
        &orchestrator,
        Arc::clone(&provider_build_context),
    );

    Ok((orchestrator, gateway, autoflow))
}

const TERMINAL_RELEASE_INTERVAL: Duration = Duration::from_secs(2);
/// 40s: dài hơn ân hạn hủy 30s của tool. Quá mức này thì giao lại cho sweep 5 phút.
const TERMINAL_RELEASE_ATTEMPTS: u32 = 20;

/// Xóa Job Session của một Background Task đã kết thúc. Trả `false` khi còn run đang hoạt động
/// hoặc chưa đọc được operation, để bên gọi thử lại.
pub(crate) async fn release_terminal_job_sessions_with_context(
    orchestrator: &Orchestrator,
    session_id: &str,
    provider_build_context: &crate::providers::ProviderBuildContext,
) -> bool {
    let Ok(ops) = orchestrator.operations().list().await else {
        return false;
    };
    let of_job = |summary: &&orchestrator::ToolOperationSummary| {
        summary.operation.continuation_key.as_deref() == Some(session_id)
    };
    if ops
        .iter()
        .filter(of_job)
        .any(|summary| summary.root_has_active_work)
    {
        return false;
    }
    for summary in ops.iter().filter(of_job) {
        if let Some(sid) =
            crate::providers::llm::gateway::muse::pool::release_recorded_job_session_with_context(
                &summary.operation,
                Some(provider_build_context),
            )
            .await
        {
            let _ = orchestrator.sessions().mark_remote_deleted(&sid).await;
        }
    }
    if let Some(sid) = crate::providers::llm::gateway::muse::pool::release_job_session_with_context(
        session_id,
        provider_build_context,
    )
    .await
    {
        let _ = orchestrator.sessions().mark_remote_deleted(&sid).await;
    }
    true
}

pub(crate) fn spawn_job_session_reaper(
    orchestrator: &Arc<Orchestrator>,
    provider_build_context: Arc<crate::providers::ProviderBuildContext>,
) {
    let mut sub = orchestrator.tasks().subscribe_all();
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        let orch_events = Arc::clone(orchestrator);
        let build_context = Arc::clone(&provider_build_context);
        handle.spawn(async move {
            while let Some(item) = sub.recv().await {
                if let orchestrator::FeedItem::Task(orchestrator::TaskEvent::Terminal { task }) =
                    item
                {
                    let is_shutdown = task.status == orchestrator::TaskStatus::Interrupted
                        && task.error_code.as_deref() == Some("SHUTTING_DOWN");
                    if is_shutdown
                        || release_terminal_job_sessions_with_context(
                            &orch_events,
                            &task.session_id,
                            &build_context,
                        )
                        .await
                    {
                        continue;
                    }
                    // `TaskTerminal` của hủy phát trước khi run dừng hẳn và không có sự kiện thứ
                    // hai, nên phải thử lại tới hết ân hạn thay vì đợi sweep 5 phút.
                    let orch_retry = Arc::clone(&orch_events);
                    let context_retry = Arc::clone(&build_context);
                    let session_id = task.session_id.clone();
                    tokio::spawn(async move {
                        for _ in 0..TERMINAL_RELEASE_ATTEMPTS {
                            tokio::time::sleep(TERMINAL_RELEASE_INTERVAL).await;
                            if release_terminal_job_sessions_with_context(
                                &orch_retry,
                                &session_id,
                                &context_retry,
                            )
                            .await
                            {
                                return;
                            }
                        }
                    });
                }
            }
        });

        let orch_sweep = Arc::clone(orchestrator);
        let context_sweep = Arc::clone(&provider_build_context);
        handle.spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(300));
            interval.tick().await;
            loop {
                interval.tick().await;
                let _ = orch_sweep.operations().sweep_stale().await;
                if let Ok(ops) = orch_sweep.operations().list().await {
                    let protected = ops
                        .iter()
                        .filter(|summary| summary.root_has_active_work)
                        .filter_map(|summary| summary.operation.continuation_key.clone())
                        .collect();
                    for sid in crate::providers::llm::gateway::muse::pool::sweep_idle_job_sessions_with_context(
                        &protected,
                        Some(&context_sweep),
                    )
                    .await
                    {
                        let _ = orch_sweep.sessions().mark_remote_deleted(&sid).await;
                    }
                    for summary in ops {
                        if !summary.root_has_active_work
                            && !summary.operation.continuation_key.as_deref().is_some_and(|key| key.starts_with(crate::providers::llm::MUSE_TASK_KEY_PREFIX))
                            && summary.operation.remote_deleted_at.is_none()
                            && let Some(sid) = crate::providers::llm::gateway::muse::pool::release_recorded_job_session_with_context(&summary.operation, Some(&context_sweep)).await
                        {
                            let _ = orch_sweep.sessions().mark_remote_deleted(&sid).await;
                        }
                    }
                }
            }
        });
    }
}
