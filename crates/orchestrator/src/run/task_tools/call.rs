//! `task_*` handlers.
use super::TaskTools;
use super::args::{invalid, opt_str, opt_u32, req_str, string_vec};
use crate::OrchestratorError;
use crate::task::{CreateTask, ScopeFilter, TaskFilter, TaskScope, TaskStatus};
use serde_json::{Value, json};

type Out = Result<Value, OrchestratorError>;

fn parse_status(raw: &str) -> Result<TaskStatus, OrchestratorError> {
    [
        TaskStatus::Queued,
        TaskStatus::Running,
        TaskStatus::Waiting,
        TaskStatus::Completed,
        TaskStatus::Failed,
        TaskStatus::Cancelled,
        TaskStatus::Interrupted,
        TaskStatus::Stopped,
    ]
    .into_iter()
    .find(|s| s.as_str() == raw)
    .ok_or_else(|| invalid(format!("unknown task status '{raw}'")))
}

impl TaskTools {
    pub(super) async fn task_create(&self, scope: &TaskScope, args: &Value) -> Out {
        let tasks = self.orch.tasks();
        let target = opt_str(args, "target_agent");
        if let Some(agent) = target
            && !tasks.available_agents().iter().any(|a| a.agent_id == agent)
        {
            return Err(invalid(format!(
                "agent '{agent}' cannot be the root of a task"
            )));
        }
        let mut req = CreateTask::new(req_str(args, "title")?, req_str(args, "prompt")?);
        req.root_agent = target.map(String::from);
        req.source = self.source;
        req.scope = scope.clone();
        req.references = string_vec(args, "related_wiki_links");
        let task = tasks.create(req).await?;
        Ok(json!({
            "task_id": task.id,
            "title": task.title,
            "agent_id": task.agent_id,
            "session_id": task.session_id,
            "status": task.status.as_str(),
            "message": format!(
                "Background task '{}' has been dispatched to agent '{}'. View live progress on the Task View UI.",
                task.title, task.agent_id
            )
        }))
    }

    pub(super) async fn task_followup(&self, scope: &TaskScope, args: &Value) -> Out {
        let followup = self
            .orch
            .tasks()
            .send_followup(
                req_str(args, "task_id")?,
                &ScopeFilter::Of(scope.clone()),
                req_str(args, "prompt")?,
            )
            .await?;
        Ok(json!({
            "followup_id": followup.id,
            "task_id": followup.task_id,
            "status": followup.status.as_str(),
            "submitted_turn_id": followup.submitted_turn_id,
        }))
    }

    pub(super) async fn task_list(&self, scope: &TaskScope, args: &Value) -> Out {
        let status = match opt_str(args, "status") {
            None | Some("all") => None,
            Some(raw) => Some(parse_status(raw)?),
        };
        let filter = TaskFilter {
            status,
            scope: ScopeFilter::Of(scope.clone()),
            limit: Some(opt_u32(args, "limit").unwrap_or(10)),
            ..TaskFilter::default()
        };
        let page = self.orch.tasks().list(&filter).await?;
        Ok(json!({
            "count": page.items.len(),
            "tasks": page.items,
            "next_cursor": page.next_cursor,
        }))
    }

    pub(super) async fn task_detail(&self, scope: &TaskScope, args: &Value) -> Out {
        let include_messages = args
            .get("include_messages")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let detail = self
            .orch
            .tasks()
            .detail(req_str(args, "task_id")?, &ScopeFilter::Of(scope.clone()))
            .await?;
        let sessions: Vec<Value> = detail
            .family
            .iter()
            .flat_map(|f| f.sessions())
            .map(|s| {
                let mut v = json!({
                    "session_id": s.session_id,
                    "parent_session_id": s.parent_session_id,
                    "agent_id": s.agent_id,
                    "run_status": s.latest_run.as_ref().map(|r| r.status.as_str()),
                    "steps": s.latest_run.as_ref().map(|r| r.steps),
                    "invocations": s.invocations.len(),
                });
                if include_messages {
                    v["recent_messages"] = s
                        .recent_messages
                        .iter()
                        .map(|m| json!({ "role": format!("{:?}", m.role).to_lowercase(), "text": m.text }))
                        .collect();
                }
                v
            })
            .collect();
        Ok(json!({
            "task": detail.task,
            "followups": detail.followups,
            "sessions": sessions,
        }))
    }

    pub(super) async fn task_cancel(&self, scope: &TaskScope, args: &Value) -> Out {
        let task = self
            .orch
            .tasks()
            .cancel(req_str(args, "task_id")?, &ScopeFilter::Of(scope.clone()))
            .await?;
        Ok(json!({ "task_id": task.id, "status": task.status.as_str(), "cancelled": true }))
    }

    pub(super) async fn task_delete(&self, scope: &TaskScope, args: &Value) -> Out {
        let id = req_str(args, "task_id")?;
        self.orch
            .tasks()
            .delete(id, &ScopeFilter::Of(scope.clone()))
            .await?;
        Ok(json!({ "task_id": id, "deleted": true }))
    }
}
