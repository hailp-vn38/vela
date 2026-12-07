//! Recipe Tasks: progress read back from the recipe session, and the separate session their
//! followups run in (the recipe root session is never extended).
use super::core::TaskCore;
use crate::recipe::{build_view, model_transcript};
use crate::task::Task;
use crate::{
    AgentMode, ErrorCode, MessageView, OrchestratorError, PageRequest, SessionPolicy,
    TaskRecipeView,
};
use serde_json::{Value, json};

impl TaskCore {
    pub(super) fn is_recipe_task(&self, task: &Task) -> bool {
        self.recipes.for_agent(&task.agent_id).is_some()
    }

    async fn recipe_messages(&self, task: &Task, page_size: u32) -> Vec<MessageView> {
        let caller = Self::caller_of(task);
        let mut request = PageRequest::first(page_size);
        let mut all = Vec::new();
        loop {
            let Ok(page) = self
                .store()
                .history_page(
                    &caller,
                    &task.session_id,
                    request,
                    self.env.runtime.page_size,
                )
                .await
            else {
                break;
            };
            all.extend(page.items);
            let Some(cursor) = page.next_cursor else {
                break;
            };
            request = PageRequest::after(cursor, page_size);
        }
        all
    }

    /// Progress of a recipe Task, `None` for any other Task.
    pub(crate) async fn recipe_view(&self, task: &Task, page_size: u32) -> Option<TaskRecipeView> {
        let recipe = self.recipes.for_agent(&task.agent_id)?;
        let params: Value = serde_json::from_str(&task.instructions).ok()?;
        let transcript = model_transcript(&self.recipe_messages(task, page_size).await);
        let root_run_error = match task.followup_session_id {
            Some(_) => crate::store::settle_sql(self.store().family_snapshot(
                &Self::caller_of(task),
                &task.session_id,
                page_size,
            ))
            .await
            .ok()
            .and_then(|family| family.root.latest_run)
            .and_then(|run| run.error)
            .map(|e| (e.code, e.message)),
            None => None,
        };
        Some(build_view(
            recipe.as_ref(),
            task,
            params,
            &transcript,
            root_run_error,
        ))
    }

    /// Session and prompt of the next followup turn. A recipe Task gets one separate session on
    /// the first followup; its first prompt carries the pinned recipe, its progress and artifacts.
    pub(super) async fn followup_target(
        &self,
        task: &Task,
        text: &str,
    ) -> Result<(String, String), OrchestratorError> {
        if !self.is_recipe_task(task) {
            let session = task
                .followup_session_id
                .as_deref()
                .unwrap_or(&task.active_session_id);
            return Ok((session.to_owned(), text.to_owned()));
        }
        if let Some(session) = &task.followup_session_id {
            return Ok((session.clone(), text.to_owned()));
        }
        let caller = Self::caller_of(task);
        let agent = self.followup_agent()?;
        let session = self
            .store()
            .create_root_session_with(&caller, &agent, &SessionPolicy::default())
            .await?;
        self.store()
            .set_followup_session(&task.id, &session)
            .await?;
        let page_size = self.env.runtime.page_size;
        let recipe = self.recipe_view(task, page_size).await;
        let artifacts = self
            .env
            .artifacts
            .list_for_family(&caller, &task.session_id)
            .await
            .unwrap_or_default();
        let context = json!({
            "task_recipe_followup": {
                "recipe": recipe.as_ref().map(|r| json!({"id": r.id, "version": r.version, "params": r.params})),
                "progress": recipe.as_ref().map(|r| &r.progress),
                "artifacts": artifacts.iter().map(|a| json!({
                    "id": a.artifact.id,
                    "name": a.artifact.name,
                    "mime_type": a.artifact.mime_type,
                    "size_bytes": a.artifact.size_bytes,
                    "producer_tool_name": a.producer_tool_name,
                })).collect::<Vec<_>>(),
            },
            "followup": text,
        });
        let prompt = serde_json::to_string_pretty(&context).map_err(|error| {
            OrchestratorError::new(
                ErrorCode::Internal,
                format!("serialize recipe followup: {error}"),
            )
        })?;
        Ok((session, prompt))
    }

    /// Agent that answers followups of recipe Tasks: the default root agent, else the first
    /// `Primary` agent that is not a recipe root.
    fn followup_agent(&self) -> Result<String, OrchestratorError> {
        if let Some(agent) = &self.default_root_agent {
            return Ok(agent.clone());
        }
        self.env
            .agents
            .list()
            .into_iter()
            .find(|a| a.mode == AgentMode::Primary && self.recipes.for_agent(&a.id).is_none())
            .map(|a| a.id)
            .ok_or_else(|| {
                OrchestratorError::new(
                    ErrorCode::InvalidInput,
                    "no agent is available for followups",
                )
            })
    }
}
