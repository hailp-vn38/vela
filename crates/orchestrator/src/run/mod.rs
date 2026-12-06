//! Runtime construction and lifecycle.
use crate::store::SessionStore;
use crate::{
    AgentDefinition, AgentRegistry, ConfigReason, HostTool, ModelGateway, OrchestratorError,
};
use std::{collections::{BTreeMap, HashSet}, path::PathBuf, sync::Arc};

pub struct OrchestratorConfig {
    pub store_dir: PathBuf,
    pub runtime: crate::RuntimeConfig,
    pub skills_dir: Option<PathBuf>,
}
impl OrchestratorConfig {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            store_dir: path.into(),
            runtime: crate::RuntimeConfig::default(),
            skills_dir: None,
        }
    }
    pub fn with_skills_dir(mut self, path: impl Into<PathBuf>) -> Self {
        self.skills_dir = Some(path.into());
        self
    }
    pub fn with_runtime(mut self, runtime: crate::RuntimeConfig) -> Self {
        self.runtime = runtime;
        self
    }
}

pub struct Orchestrator {
    store: SessionStore,
    agents: AgentRegistry,
    gateway: Arc<dyn ModelGateway>,
    emitter: crate::feed::Emitter,
    supervisor: supervisor::Supervisor,
    recovery: recovery::Recovery,
    artifacts: crate::artifact::ArtifactStore,
    runtime: crate::RuntimeConfig,
    page_size: u32,
}

pub struct Sessions<'a>(&'a Orchestrator);
impl Sessions<'_> {
    pub async fn history(
        &self,
        caller: &crate::CallerContext,
        session_id: &str,
        page: crate::types::PageRequest,
    ) -> Result<crate::types::Page<crate::types::MessageView>, OrchestratorError> {
        crate::store::settle_sql(self.0.store.history_page(
            caller,
            session_id,
            page,
            self.0.page_size,
        ))
        .await
    }

    pub async fn result(
        &self,
        caller: &crate::CallerContext,
        session_id: &str,
        turn_id: &str,
    ) -> Result<crate::types::AgentResult, OrchestratorError> {
        crate::store::settle_sql(self.0.store.result(caller, session_id, turn_id)).await
    }

    pub async fn submit(
        &self,
        caller: &crate::CallerContext,
        session_id: &str,
        text: &str,
    ) -> Result<crate::types::AcceptedTurn, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        if text.trim().is_empty() {
            return Err(OrchestratorError::new(
                crate::ErrorCode::InvalidInput,
                "text must not be empty",
            ));
        }
        let turn = crate::store::settle_sql(self.0.store.admit_turn_with_artifacts(
                caller,
                session_id,
                text,
                |agent_id| recovery::route_of(&self.0.agents, self.0.gateway.as_ref(), agent_id),
                &[],
                0,
                None,
            ))
            .await?;
        self.0
            .emitter
            .committed_session(session_id, None, "session.changed", serde_json::json!({}))
            .await;
        self.0.supervisor.notify();
        Ok(turn)
    }

    /// Cancels the active run of a session and of the child it is waiting on. Idempotent.
    pub async fn cancel(
        &self,
        caller: &crate::CallerContext,
        session_id: &str,
    ) -> Result<(), OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        crate::store::settle_sql(async {
            self.0.store.authorize(caller, session_id).await?;
            // Parent first: it stops before its child is cancelled, so no fake child result is stored.
            for run_id in self.0.store.active_run_family(session_id).await? {
                if self.0.supervisor.cancel_run(&run_id).await {
                    continue;
                }
                let cancelled = self
                    .0
                    .store
                    .finish_run_without_final(
                        &run_id,
                        crate::types::RunStatus::Cancelled,
                        "CANCELLED",
                        "the run was cancelled",
                    )
                    .await?;
                if cancelled {
                    self.0
                        .emitter
                        .run_terminal(&run_id, crate::types::RunStatus::Cancelled, Some("CANCELLED"))
                        .await;
                } else {
                    // A worker was spawned in between.
                    self.0.supervisor.cancel_run(&run_id).await;
                }
            }
            Ok(())
        })
        .await
    }

    /// Resumes a session (and the descendants it waits for) parked in `waiting_retry`/`waiting_user`.
    pub async fn resume_waiting(
        &self,
        caller: &crate::CallerContext,
        session_id: &str,
    ) -> Result<(), OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0.store.authorize(caller, session_id).await?;
        let report = self.0.recovery.resume_waiting(&self.0.store, session_id).await?;
        if report.resumed == 0 {
            let message = if report.blocked + report.exhausted > 0 {
                "the waiting turn could not be resumed: recovery is blocked or exhausted"
            } else {
                "the session is not waiting to be resumed"
            };
            return Err(OrchestratorError::new(crate::ErrorCode::InvalidInput, message));
        }
        self.0.supervisor.notify();
        Ok(())
    }

    /// The run of a descendant this session is waiting for, with its retry reason and schedule.
    pub async fn waiting_descendant(
        &self,
        caller: &crate::CallerContext,
        session_id: &str,
    ) -> Result<Option<crate::types::WaitingDescendant>, OrchestratorError> {
        self.0.store.authorize(caller, session_id).await?;
        crate::store::settle_sql(self.0.store.waiting_descendant(session_id)).await
    }

    pub async fn create(
        &self,
        caller: &crate::CallerContext,
        agent_id: &str,
    ) -> Result<String, OrchestratorError> {
        self.create_with_policy(caller, agent_id, crate::types::SessionPolicy::default())
            .await
    }
    pub async fn create_with_policy(
        &self,
        caller: &crate::CallerContext,
        agent_id: &str,
        policy: crate::types::SessionPolicy,
    ) -> Result<String, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        let agent =
            self.0.agents.get(agent_id).ok_or_else(|| {
                OrchestratorError::new(crate::ErrorCode::NotFound, "agent not found")
            })?;
        if agent.mode == crate::AgentMode::Subagent {
            return Err(OrchestratorError::new(
                crate::ErrorCode::PermissionDenied,
                "agent cannot be used as a root session",
            ));
        }
        crate::store::settle_sql(self.0.store.create_root_session_with(caller, agent_id, &policy))
            .await
    }
}
pub struct OrchestratorBuilder {
    config: OrchestratorConfig,
    gateway: Option<Arc<dyn ModelGateway>>,
    agents: Vec<AgentDefinition>,
    tools: Vec<Arc<dyn HostTool>>,
}
impl Orchestrator {
    #[cfg(feature = "test-support")]
    pub fn set_drop_admission_triggers(&self, enabled: bool) {
        self.supervisor.set_drop_triggers(enabled);
    }
    #[cfg(feature = "test-support")]
    pub fn fail_next_admission_before_commit(&self) {
        self.store
            .fail_admission
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
    pub async fn subscribe(
        &self,
        caller: &crate::CallerContext,
        session_id: &str,
    ) -> Result<crate::Subscription, OrchestratorError> {
        self.store.authorize(caller, session_id).await?;
        Ok(self.emitter.feed().subscribe(session_id))
    }
    pub fn sessions(&self) -> Sessions<'_> {
        Sessions(self)
    }
    pub fn builder(config: OrchestratorConfig) -> OrchestratorBuilder {
        OrchestratorBuilder {
            config,
            gateway: None,
            agents: Vec::new(),
            tools: Vec::new(),
        }
    }
    /// Stops admission, drains, cancels cooperatively, joins every task, then closes the store and
    /// releases the owner lock. Interrupted runs resume at the next startup. Calling it again is a no-op.
    pub async fn shutdown(&self) -> Result<(), OrchestratorError> {
        self.supervisor.shutdown().await?;
        self.emitter.feed().close();
        self.store.close().await;
        Ok(())
    }
}
impl OrchestratorBuilder {
    pub fn gateway(mut self, gateway: Arc<dyn ModelGateway>) -> Self {
        self.gateway = Some(gateway);
        self
    }
    pub fn agents(mut self, agents: Vec<AgentDefinition>) -> Self {
        self.agents = agents;
        self
    }
    pub fn host_tools(mut self, tools: Vec<Arc<dyn HostTool>>) -> Self {
        self.tools = tools;
        self
    }
    pub async fn build(self) -> Result<Orchestrator, OrchestratorError> {
        self.config.runtime.validate()?;
        let gateway: Arc<dyn ModelGateway> = Arc::new(router::GatewayRouter::new(vec![
            self.gateway.ok_or_else(|| {
                OrchestratorError::config(ConfigReason::NoProviders, "model gateway required")
            })?,
        ]));
        let mut providers = HashSet::new();
        for provider in gateway.providers() {
            if provider.id.trim().is_empty() {
                return Err(OrchestratorError::config(
                    ConfigReason::EmptyProviderId,
                    "provider id must not be empty",
                ));
            }
            if !providers.insert(provider.id.clone()) {
                return Err(OrchestratorError::config(
                    ConfigReason::DuplicateProviderId,
                    format!("duplicate provider '{}'", provider.id),
                ));
            }
        }
        if providers.is_empty() {
            return Err(OrchestratorError::config(
                ConfigReason::NoProviders,
                "at least one provider is required",
            ));
        }
        let mut tools = HashSet::new();
        for tool in &self.tools {
            let descriptor = tool.descriptor();
            crate::tool::validate_descriptor(&descriptor)?;
            if tool.timeout().is_some_and(|t| t.is_zero()) {
                return Err(OrchestratorError::config(
                    ConfigReason::InvalidTimeout,
                    format!("tool '{}': timeout must be > 0", descriptor.name),
                ));
            }
            if !tools.insert(descriptor.name.clone()) {
                return Err(OrchestratorError::config(
                    ConfigReason::DuplicateTool,
                    format!("duplicate tool '{}'", descriptor.name),
                ));
            }
        }
        let agents = AgentRegistry::build(self.agents, &providers, &tools).await?;
        let store = SessionStore::open(&self.config.store_dir).await?;
        let emitter = crate::feed::Emitter::new(
            crate::feed::ExecutionFeed::new(
                self.config.runtime.event_capacity,
                self.config.runtime.event_delta_max_bytes,
                Vec::new(),
            ),
            store.clone(),
        );
        let skills = match &self.config.skills_dir {
            Some(path) => {
                crate::scan_skill_catalog(path, self.config.runtime.skill_max_bytes)
                    .await?
                    .manager
            }
            None => crate::skill::SkillManager::empty(self.config.runtime.skill_max_bytes),
        };
        let artifacts = crate::artifact::ArtifactStore::open(
            store.clone(),
            &self.config.store_dir,
            crate::artifact::ArtifactLimits::from_runtime(&self.config.runtime),
            None,
        )
        .await?;
        let tool_map: Arc<BTreeMap<String, Arc<dyn HostTool>>> = Arc::new(
            self.tools
                .into_iter()
                .map(|tool| (tool.descriptor().name, tool))
                .collect(),
        );
        let page_size = self.config.runtime.page_size;
        let recovery = recovery::Recovery::new(
            agents.clone(),
            gateway.clone(),
            executor::permissions::replay_safe_names(&tool_map),
            self.config.runtime.max_resume_attempts,
        );
        recovery.at_startup(&store).await?;
        let env = turn::Env {
            store: store.clone(),
            agents: agents.clone(),
            gateway: gateway.clone(),
            emitter: emitter.clone(),
            artifacts: artifacts.clone(),
            tools: tool_map,
            runtime: self.config.runtime.clone(),
            skills: Arc::new(skills),
            shutdown: tokio_util::sync::CancellationToken::new(),
            wake: Arc::new(tokio::sync::Notify::new()),
            drop_wakes: Arc::default(),
        };
        let supervisor = supervisor::Supervisor::start(env, recovery.clone());
        Ok(Orchestrator {
            store,
            agents,
            gateway,
            emitter,
            supervisor,
            recovery,
            artifacts,
            runtime: self.config.runtime,
            page_size,
        })
    }
}

mod compaction;
#[cfg(feature = "test-support")]
pub(crate) use compaction::SUMMARY_SYSTEM;
mod executor;
mod prompt;
mod recovery;
mod resolve;
mod router;
#[cfg(test)]
#[path = "router_tests.rs"]
mod router_tests;
mod subagent;
mod supervisor;
mod turn;
