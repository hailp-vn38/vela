use super::super::SessionStore;
use super::super::artifact::PublishError;
use super::super::codec::{
    budget_json, db, new_id, parse_budget, parse_policy, policy_json, text_json,
};
use super::super::run::{turn_active_secs_on, turn_tokens_on};
use super::super::types::{ChildAdmission, ChildAdmitError, ChildTarget, RunRoute};
use crate::error::{ErrorCode, OrchestratorError};
use crate::types::{AcceptedTurn, ArtifactRef, CallerContext, RunBudget, SessionPolicy};
use sqlx::Row;

/// Thân của [`SessionStore::admit_child_turn`]; caller commit/rollback. Câu lệnh đầu tiên là
/// một ghi no-op để lấy write lock ngay (tránh `SQLITE_BUSY_SNAPSHOT`) và đọc link hiện có.
pub(super) async fn admit_child_inner(
    conn: &mut sqlx::SqliteConnection,
    invocation_id: &str,
    target: ChildTarget<'_>,
    prompt: &str,
    resolve: impl Fn(&str) -> Option<RunRoute>,
    now: i64,
) -> Result<ChildAdmission, ChildAdmitError> {
    let link = sqlx::query(
        "UPDATE tool_invocations SET status = status WHERE id = ?1 \
         RETURNING session_id, run_id, tool_name, child_session_id, child_turn_id",
    )
    .bind(invocation_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(db("lock parent invocation"))?;
    let Some(link) = link else {
        return Err(ChildAdmitError::ParentUnavailable);
    };
    let tool_name: String = link.try_get("tool_name").map_err(db("read tool name"))?;
    let parent_session: String = link.try_get("session_id").map_err(db("read session"))?;
    let run_id: String = link.try_get("run_id").map_err(db("read run"))?;
    let linked_session: Option<String> = link
        .try_get("child_session_id")
        .map_err(db("read child session"))?;
    let linked_turn: Option<String> = link
        .try_get("child_turn_id")
        .map_err(db("read child turn"))?;
    if tool_name != "subagent" {
        return Err(ChildAdmitError::ParentUnavailable);
    }
    if let (Some(session_id), Some(turn_id)) = (linked_session, linked_turn) {
        return Ok(ChildAdmission {
            session_id,
            turn_id,
            created: false,
        });
    }

    let parent_run = sqlx::query(
        "SELECT turn_id, budget_json FROM agent_runs WHERE id = ?1 AND status = 'running'",
    )
    .bind(&run_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(db("check parent run"))?;
    let Some(parent_run) = parent_run else {
        return Err(ChildAdmitError::ParentUnavailable);
    };
    let parent_turn_id: String = parent_run
        .try_get("turn_id")
        .map_err(db("read parent turn"))?;
    let parent_budget_raw: Option<String> = parent_run
        .try_get("budget_json")
        .map_err(db("read parent budget"))?;
    let child_budget_json = if let Some(parent_budget) = parse_budget(parent_budget_raw.as_deref())
    {
        let used_active = turn_active_secs_on(
            &mut *conn,
            &parent_session,
            &parent_turn_id,
            &parent_budget,
            now,
        )
        .await?;
        let used_tokens = turn_tokens_on(&mut *conn, &parent_session, &parent_turn_id).await?;
        let remaining_active = parent_budget.active_limit_secs.saturating_sub(used_active);
        let child_budget = RunBudget {
            started_at: now,
            total_deadline_at: parent_budget
                .total_deadline_at
                .saturating_sub(parent_budget.reserve_secs.min(i64::MAX as u64) as i64),
            active_limit_secs: remaining_active.saturating_sub(parent_budget.reserve_secs),
            reserve_secs: parent_budget.reserve_secs,
            max_tokens: parent_budget
                .max_tokens
                .map(|m| m.saturating_sub(used_tokens)),
            waited_secs: 0,
        };
        Some(budget_json(&child_budget))
    } else {
        None
    };
    let parent = sqlx::query(
        "SELECT parent_session_id, owner_id, workspace_id, permissions_json \
         FROM sessions WHERE id = ?1",
    )
    .bind(&parent_session)
    .fetch_optional(&mut *conn)
    .await
    .map_err(db("load parent session"))?
    .ok_or(ChildAdmitError::ParentUnavailable)?;
    let grandparent: Option<String> = parent
        .try_get("parent_session_id")
        .map_err(db("read parent link"))?;
    if grandparent.is_some() {
        return Err(ChildAdmitError::DepthLimit);
    }
    let owner: String = parent.try_get("owner_id").map_err(db("read owner"))?;
    let workspace: String = parent
        .try_get("workspace_id")
        .map_err(db("read workspace"))?;
    let parent_permissions: Option<String> = parent
        .try_get("permissions_json")
        .map_err(db("read policy"))?;
    // Quyền của child = AgentDefinition(child) ∩ trần do host đặt cho child ở root session;
    // policy dành cho chính Root không áp xuống child.
    let parent_policy = parse_policy(parent_permissions.as_deref());
    let permissions = policy_json(&SessionPolicy {
        allowed_tools: parent_policy.child_allowed_tools,
        allowed_skills: parent_policy.child_allowed_skills,
        ..SessionPolicy::default()
    });

    let (child_session, agent_id) = match target {
        ChildTarget::New { agent_id } => {
            let id = new_id();
            // Child chỉ mang trần quyền host đặt cho child (không kế thừa policy của Root).
            sqlx::query(
                "INSERT INTO sessions(id, parent_session_id, agent_id, owner_id, workspace_id, \
                 permissions_json) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            )
            .bind(&id)
            .bind(&parent_session)
            .bind(agent_id)
            .bind(&owner)
            .bind(&workspace)
            .bind(&permissions)
            .execute(&mut *conn)
            .await
            .map_err(db("create child session"))?;
            (id, agent_id.to_owned())
        }
        ChildTarget::Resume {
            session_id,
            agent_id,
        } => {
            let row = sqlx::query(
                "SELECT agent_id, parent_session_id, owner_id, workspace_id, status \
                 FROM sessions WHERE id = ?1",
            )
            .bind(session_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(db("load child session"))?;
            // Không phân biệt "không tồn tại" với "của parent/owner khác": không lộ sự tồn tại.
            let Some(row) = row else {
                return Err(ChildAdmitError::NotChild);
            };
            let row_parent: Option<String> = row
                .try_get("parent_session_id")
                .map_err(db("read child parent"))?;
            let row_owner: String = row.try_get("owner_id").map_err(db("read owner"))?;
            let row_workspace: String =
                row.try_get("workspace_id").map_err(db("read workspace"))?;
            if row_parent.as_deref() != Some(parent_session.as_str())
                || row_owner != owner
                || row_workspace != workspace
            {
                return Err(ChildAdmitError::NotChild);
            }
            let status: String = row.try_get("status").map_err(db("read status"))?;
            if status == "archived" {
                return Err(ChildAdmitError::Archived);
            }
            let child_agent: String = row.try_get("agent_id").map_err(db("read agent"))?;
            if child_agent != agent_id {
                return Err(ChildAdmitError::AgentMismatch);
            }
            if crate::store::recovery::session_awaits_reconciliation(&mut *conn, session_id).await?
            {
                return Err(ChildAdmitError::Blocked);
            }
            (session_id.to_owned(), child_agent)
        }
    };

    let route = resolve(&agent_id).ok_or(ChildAdmitError::RouteUnavailable)?;
    let seq: i64 = sqlx::query_scalar(
        "UPDATE sessions SET next_sequence = next_sequence + 1, \
         state_revision = state_revision + 1, updated_at = unixepoch() \
         WHERE id = ?1 RETURNING next_sequence - 1",
    )
    .bind(&child_session)
    .fetch_one(&mut *conn)
    .await
    .map_err(db("claim child sequence"))?;
    let turn_id = new_id();
    let inserted = sqlx::query(
        "INSERT INTO agent_runs(id, session_id, agent_id, turn_id, resume_attempt, \
         provider_id, model_id, provider_config_fingerprint, status, started_at, budget_json) \
         VALUES(?1, ?2, ?3, ?4, 0, ?5, ?6, ?7, 'running', ?8, ?9)",
    )
    .bind(new_id())
    .bind(&child_session)
    .bind(&agent_id)
    .bind(&turn_id)
    .bind(&route.provider_id)
    .bind(&route.model_id)
    .bind(&route.fingerprint)
    .bind(now)
    .bind(child_budget_json)
    .execute(&mut *conn)
    .await;
    match inserted {
        Ok(_) => {}
        Err(sqlx::Error::Database(d)) if d.is_unique_violation() => {
            return Err(ChildAdmitError::Busy);
        }
        Err(e) => return Err(db("claim child run")(e).into()),
    }
    sqlx::query(
        "INSERT INTO messages(id, session_id, sequence, role, content_json, turn_id) \
         VALUES(?1, ?2, ?3, 'user', ?4, ?5)",
    )
    .bind(new_id())
    .bind(&child_session)
    .bind(seq)
    .bind(text_json(prompt))
    .bind(&turn_id)
    .execute(&mut *conn)
    .await
    .map_err(db("insert child input"))?;
    sqlx::query(
        "UPDATE tool_invocations SET child_session_id = ?2, child_turn_id = ?3 WHERE id = ?1",
    )
    .bind(invocation_id)
    .bind(&child_session)
    .bind(&turn_id)
    .execute(&mut *conn)
    .await
    .map_err(db("link child turn"))?;
    // Link mới là state parent-visible: bump revision của parent đúng một lần.
    sqlx::query(
        "UPDATE sessions SET state_revision = state_revision + 1, updated_at = unixepoch() \
         WHERE id = ?1",
    )
    .bind(&parent_session)
    .execute(&mut *conn)
    .await
    .map_err(db("bump parent revision"))?;
    Ok(ChildAdmission {
        session_id: child_session,
        turn_id,
        created: true,
    })
}
