//! Reads of Tasks: records, detail, history, artifacts, catalog and event subscriptions.
use super::Tasks;
use crate::task::{AgentCatalogEntry, ScopeFilter, Task, TaskDetail, TaskFilter, TaskScope};
use crate::{
    AgentMode, ArtifactDownload, ArtifactRef, FamilyArtifact, MessageView, OrchestratorError, Page,
    PageRequest, TaskSubscription,
};

impl Tasks<'_> {
    pub async fn get(&self, id: &str, scope: &ScopeFilter) -> Result<Task, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0.tasks.store().get_task(scope, id).await
    }

    pub async fn list(&self, filter: &TaskFilter) -> Result<Page<Task>, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0
            .tasks
            .store()
            .list_tasks(filter, self.0.runtime.page_size)
            .await
    }

    /// Number of Tasks matching `filter`, for numbered pages (`TaskFilter::offset`).
    pub async fn count(&self, filter: &TaskFilter) -> Result<u64, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0.tasks.store().count_tasks(filter).await
    }

    pub async fn detail(
        &self,
        id: &str,
        scope: &ScopeFilter,
    ) -> Result<TaskDetail, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        let store = self.0.tasks.store();
        let task = store.get_task(scope, id).await?;
        let caller = caller_of(&task);
        let family = crate::store::settle_sql(store.family_snapshot(
            &caller,
            &task.active_session_id,
            self.0.runtime.page_size,
        ))
        .await
        .ok();
        let followups = store.list_followups(&task.id).await?;
        let artifacts = self.family_artifacts(&task).await?;
        let recipe = self
            .0
            .tasks
            .recipe_view(&task, self.0.runtime.page_size)
            .await;
        Ok(TaskDetail {
            task,
            followups,
            family,
            artifacts,
            recipe,
        })
    }

    /// Messages of the Task's active root session.
    pub async fn agent_history(
        &self,
        id: &str,
        scope: &ScopeFilter,
        page: PageRequest,
    ) -> Result<Page<MessageView>, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        let task = self.0.tasks.store().get_task(scope, id).await?;
        self.0
            .tasks
            .store()
            .history_page(
                &caller_of(&task),
                &task.active_session_id,
                page,
                self.0.runtime.page_size,
            )
            .await
    }

    pub async fn list_artifacts(
        &self,
        id: &str,
        scope: &ScopeFilter,
    ) -> Result<Vec<FamilyArtifact>, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        let task = self.0.tasks.store().get_task(scope, id).await?;
        self.family_artifacts(&task).await
    }

    pub async fn open_artifact(
        &self,
        id: &str,
        scope: &ScopeFilter,
        artifact_id: &str,
    ) -> Result<ArtifactDownload, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        let task = self.0.tasks.store().get_task(scope, id).await?;
        let caller = caller_of(&task);
        let first = self
            .0
            .artifacts
            .open_for_family(&caller, &task.session_id, artifact_id)
            .await;
        match (first, task.followup_session_id.as_deref()) {
            (Err(_), Some(followup)) => {
                self.0
                    .artifacts
                    .open_for_family(&caller, followup, artifact_id)
                    .await
            }
            (result, _) => result,
        }
    }

    pub async fn read_artifact_bytes(
        &self,
        id: &str,
        scope: &ScopeFilter,
        artifact_id: &str,
    ) -> Result<(ArtifactRef, Vec<u8>), OrchestratorError> {
        let download = self.open_artifact(id, scope, artifact_id).await?;
        let meta = download.metadata().clone();
        Ok((meta, download.read_all().await?))
    }

    /// Recipes registered on the builder, for a host that lets users start them.
    pub fn available_recipes(&self) -> Vec<crate::RecipeMetadata> {
        self.0.tasks.recipes.metadata()
    }

    /// Agents a caller may choose as a Task root: `Primary` only, recipe roots excluded (a recipe
    /// is started with `CreateTask::recipe`). An `All` agent can still be
    /// named explicitly in `CreateTask::root_agent`.
    pub fn available_agents(&self) -> Vec<AgentCatalogEntry> {
        self.0
            .agents
            .list()
            .into_iter()
            .filter(|a| {
                a.mode == AgentMode::Primary && self.0.tasks.recipes.for_agent(&a.id).is_none()
            })
            .map(|a| AgentCatalogEntry {
                agent_id: a.id,
                description: a.description,
            })
            .collect()
    }

    pub fn subscribe(&self, scope: TaskScope) -> Result<TaskSubscription, OrchestratorError> {
        scope.validate()?;
        Ok(self.0.emitter.feed().subscribe_tasks(Some(scope)))
    }

    /// Events of every scope (Admin).
    pub fn subscribe_all(&self) -> TaskSubscription {
        self.0.emitter.feed().subscribe_tasks(None)
    }

    async fn family_artifacts(
        &self,
        task: &Task,
    ) -> Result<Vec<FamilyArtifact>, OrchestratorError> {
        let caller = caller_of(task);
        let mut all = self
            .0
            .artifacts
            .list_for_family(&caller, &task.session_id)
            .await?;
        if let Some(followup) = task.followup_session_id.as_deref() {
            all.extend(self.0.artifacts.list_for_family(&caller, followup).await?);
        }
        Ok(all)
    }
}

fn caller_of(task: &Task) -> crate::CallerContext {
    TaskScope::new(&task.owner_id, &task.workspace_id).to_caller_context()
}
