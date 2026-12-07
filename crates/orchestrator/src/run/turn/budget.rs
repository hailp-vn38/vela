//! Where a turn stands against the `RunBudget` it was submitted with.
use super::Env;
use crate::OrchestratorError;
use crate::store::RunRecord;

/// Guidance sent to the model once more than 80% of the budget is used (not persisted).
pub(super) const WRAP_UP_GUIDANCE: &str = "More than 80% of the execution budget for this task has been used. Wrap up your current work and prepare a final summary soon.";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct BudgetState {
    /// 80% or more is used, but not all of it.
    pub wrap_up: bool,
    /// Active time, total deadline or tokens are used up.
    pub exhausted: bool,
}

/// Measured over the whole turn, across attempts. A run without a budget is never limited.
pub(super) async fn state(env: &Env, run: &RunRecord) -> Result<BudgetState, OrchestratorError> {
    crate::store::settle_sql(async {
        let Some(budget) = env.store.run_budget(&run.run_id).await? else {
            return Ok(BudgetState::default());
        };
        let active_secs = env
            .store
            .turn_active_secs(&run.session_id, &run.turn_id, &budget)
            .await?;
        let tokens = env.store.turn_tokens(&run.session_id, &run.turn_id).await?;
        let now = env.store.now_secs();
        let span = u64::try_from(
            budget
                .total_deadline_at
                .saturating_sub(budget.started_at)
                .max(0),
        )
        .unwrap_or(0);
        let elapsed = u64::try_from(now.saturating_sub(budget.started_at).max(0)).unwrap_or(0);
        let exhausted = active_secs >= budget.active_limit_secs
            || now >= budget.total_deadline_at
            || budget.max_tokens.is_some_and(|max| tokens >= max);
        let near =
            |used: u64, limit: u64| limit > 0 && used.saturating_mul(5) >= limit.saturating_mul(4);
        let wrap_up = !exhausted
            && (near(active_secs, budget.active_limit_secs)
                || near(elapsed, span)
                || budget.max_tokens.is_some_and(|max| near(tokens, max)));
        Ok(BudgetState { wrap_up, exhausted })
    })
    .await
}
