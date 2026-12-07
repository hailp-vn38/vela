//! `Tasks::create`: dedupe, root agent check, and one transaction for session, Task and first turn.
use super::{TaskCore, Tasks};
use crate::artifact::ArtifactStore;
use crate::run::supervisor::Supervisor;
use crate::store::{NewTask, ScheduleFire, TaskInsertError};
use crate::task::{CreateTask, Task, TaskEvent};
use crate::{AgentMode, ArtifactRef, ErrorCode, MAX_SUBMIT_ARTIFACTS, OrchestratorError};
use std::sync::Arc;

fn invalid(message: impl Into<String>) -> OrchestratorError {
    OrchestratorError::new(ErrorCode::InvalidInput, message)
}

fn prompt_with_artifacts(text: &str, refs: &[ArtifactRef]) -> String {
    if refs.is_empty() {
        return text.to_owned();
    }
    let mut out = format!("{text}\n\nAttached input artifacts:");
    for r in refs {
        out.push_str(&format!(
            "\n- {} ({}, {} bytes, mime={})",
            r.id, r.name, r.size_bytes, r.mime_type
        ));
    }
    out
}

/// What creating a Task needs from the runtime. The scheduler loop holds a clone, so it creates
/// Tasks through the same path as [`Tasks::create`] without borrowing the `Orchestrator`.
#[derive(Clone)]
pub(in crate::run) struct TaskCtx {
    pub(in crate::run) supervisor: Arc<Supervisor>,
    pub(in crate::run) artifacts: ArtifactStore,
    pub(in crate::run) tasks: Arc<TaskCore>,
}

impl Tasks<'_> {
    /// Creates a Task and submits its first turn. With a `dedupe_key`, an unfinished Task of the
    /// same key is returned instead (also under concurrent calls).
    pub async fn create(&self, req: CreateTask) -> Result<Task, OrchestratorError> {
        let created = self.0.task_ctx().create(req, None).await?;
        created.ok_or_else(|| OrchestratorError::new(ErrorCode::Internal, "task was not created"))
    }
}

impl TaskCtx {
    /// `None` only when `fire` no longer applies (the schedule fired or changed meanwhile); no
    /// Task is created then.
    pub(in crate::run) async fn create(
        &self,
        mut req: CreateTask,
        fire: Option<ScheduleFire>,
    ) -> Result<Option<Task>, OrchestratorError> {
        let _admission = self.supervisor.admission().await?;
        let core = &self.tasks;
        req.scope.validate()?;
        if let Some(recipe) = req.recipe.take() {
            self.prepare_recipe(&mut req, recipe)?;
        }
        let title = req.title.trim().to_owned();
        let text = req.instructions.trim().to_owned();
        if title.is_empty() || text.is_empty() {
            return Err(invalid("task title and instructions must not be empty"));
        }
        let key = req
            .dedupe_key
            .as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty());
        if let Some(key) = key
            && let Some(existing) = core.store().find_active_task_by_key(key).await?
        {
            return Ok(Some(existing));
        }
        let caller = req.scope.to_caller_context();
        let existing_session = req
            .existing_session_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let agent_id = match &existing_session {
            Some(session) => {
                let agent = core.store().get_session(&caller, session).await?.agent_id;
                if req.root_agent.as_deref().is_some_and(|r| r != agent) {
                    return Err(invalid("root_agent differs from the agent of the session"));
                }
                agent
            }
            None => self.pick_root_agent(req.root_agent.as_deref())?,
        };
        let definition = core
            .env
            .agents
            .get(&agent_id)
            .ok_or_else(|| invalid(format!("agent '{agent_id}' is not configured")))?;
        if definition.mode == AgentMode::Subagent {
            return Err(invalid(format!(
                "agent '{agent_id}' is a subagent and cannot be the root of a task"
            )));
        }
        if req.input_artifacts.len() > MAX_SUBMIT_ARTIFACTS {
            return Err(invalid(format!(
                "at most {MAX_SUBMIT_ARTIFACTS} artifacts may be submitted at once"
            )));
        }
        let mut staged = Vec::new();
        for input in req.input_artifacts {
            match self
                .artifacts
                .stage(&caller.owner_id, &caller.workspace_id, input)
                .await
            {
                Ok(item) => staged.push(item),
                Err(error) => {
                    self.artifacts.discard_staged(&staged).await;
                    return Err(crate::artifact::map_tool_error_to_orchestrator(error));
                }
            }
        }
        let refs: Vec<ArtifactRef> = staged.iter().map(|s| s.reference.clone()).collect();
        let prompt = prompt_with_artifacts(&text, &refs);
        let budget = core.budget_for(req.source);
        let env = &core.env;
        for _ in 0..3 {
            let new = NewTask {
                id: crate::store::new_id(),
                caller: caller.clone(),
                title: title.clone(),
                instructions: text.clone(),
                agent_id: agent_id.clone(),
                source: req.source,
                schedule_id: req.schedule_id.clone(),
                dedupe_key: key.map(str::to_owned),
                references: req.references.clone(),
                existing_session_id: existing_session.clone(),
                now_ms: core.now_ms(),
                fire: fire.clone(),
            };
            let created = crate::store::settle_sql(env.store.create_task_with_first_turn(
                new.clone(),
                &prompt,
                |id| crate::run::recovery::route_of(&env.agents, env.gateway.as_ref(), id),
                crate::store::StagedInputs {
                    artifacts: &staged,
                    workspace_quota_bytes: self.artifacts.workspace_quota_bytes(),
                },
                Some(&budget),
            ))
            .await;
            match created {
                Ok(task) => return Ok(Some(self.announce(task).await)),
                Err(TaskInsertError::DuplicateKey) => {
                    if let Some(key) = key
                        && let Some(existing) = env.store.find_active_task_by_key(key).await?
                    {
                        self.artifacts.discard_staged(&staged).await;
                        return Ok(Some(existing));
                    }
                }
                Err(TaskInsertError::SessionBusy) if staged.is_empty() => {
                    let queued = env.store.create_queued_task(new, &prompt).await;
                    return match queued {
                        Ok(task) => Ok(Some(self.announce(task).await)),
                        Err(TaskInsertError::DuplicateKey) => {
                            let key = key.unwrap_or_default();
                            env.store
                                .find_active_task_by_key(key)
                                .await?
                                .map(Some)
                                .ok_or_else(|| {
                                    OrchestratorError::new(
                                        ErrorCode::Unavailable,
                                        "task key conflict",
                                    )
                                })
                        }
                        Err(TaskInsertError::AlreadyFired) => Ok(None),
                        Err(TaskInsertError::SessionBusy) => Err(OrchestratorError::new(
                            ErrorCode::SessionBusy,
                            "the session already has an active run",
                        )),
                        Err(TaskInsertError::Other(e)) => Err(e),
                    };
                }
                Err(TaskInsertError::AlreadyFired) => {
                    self.artifacts.discard_staged(&staged).await;
                    return Ok(None);
                }
                Err(TaskInsertError::SessionBusy) => {
                    self.artifacts.discard_staged(&staged).await;
                    return Err(OrchestratorError::new(
                        ErrorCode::SessionBusy,
                        "the session already has an active run",
                    ));
                }
                Err(TaskInsertError::Other(error)) => {
                    self.artifacts.discard_staged(&staged).await;
                    return Err(error);
                }
            }
        }
        self.artifacts.discard_staged(&staged).await;
        Err(OrchestratorError::new(
            ErrorCode::Unavailable,
            "task key kept changing; retry",
        ))
    }

    /// Validates the recipe parameters; they become the Task's instructions and the first user
    /// message, which is where the recipe runtime reads them back from.
    fn prepare_recipe(
        &self,
        req: &mut CreateTask,
        request: crate::TaskRecipeRequest,
    ) -> Result<(), OrchestratorError> {
        let recipes = &self.tasks.recipes;
        let recipe = recipes
            .get(&request.id)
            .ok_or_else(|| invalid(format!("recipe '{}' is not registered", request.id)))?;
        let meta = recipe.metadata();
        let params = recipe
            .validate_params(&request.params)
            .map_err(crate::recipe::validation_error)?;
        if req.title.trim().is_empty() {
            req.title = recipe
                .title_for_params(&params)
                .filter(|title| !title.trim().is_empty())
                .unwrap_or_else(|| format!("{} v{}", meta.title, meta.version));
        }
        let root = crate::recipe::root_agent_id(&meta.id);
        if req.root_agent.as_deref().is_some_and(|agent| agent != root) {
            return Err(invalid("root_agent must be the recipe's own root agent"));
        }
        req.root_agent = Some(root);
        req.instructions = params.to_string();
        Ok(())
    }

    async fn announce(&self, task: Task) -> Task {
        let core = &self.tasks;
        core.env
            .emitter
            .committed_session(
                &task.session_id,
                None,
                "session.changed",
                serde_json::json!({}),
            )
            .await;
        self.supervisor.notify();
        core.emit(TaskEvent::Created { task: task.clone() });
        core.ensure_watcher(task.clone());
        task
    }

    fn pick_root_agent(&self, requested: Option<&str>) -> Result<String, OrchestratorError> {
        let core = &self.tasks;
        if let Some(id) = requested.or(core.default_root_agent.as_deref()) {
            return Ok(id.to_owned());
        }
        core.env
            .agents
            .list()
            .into_iter()
            .find(|a| a.mode == AgentMode::Primary && core.recipes.for_agent(&a.id).is_none())
            .map(|a| a.id)
            .ok_or_else(|| invalid("no root agent is available for tasks"))
    }
}
