//! The wiki tool catalog: one definition and one implementation per tool,
//! shared by agents, Admin Ask and MCP. Timeouts and concurrency limits are
//! the caller's business.

mod budget;
mod catalog;
mod paths;
mod policy;
mod read;
mod result;
mod types;
mod write;

#[cfg(test)]
mod tests;

pub use budget::ReadBudget;
pub use policy::{Policy, is_read_only, needs_write};
pub use result::ToolResult;
pub use types::{Access, CallCtx, ToolError, ToolSpec};

use crate::Wiki;
use serde_json::Value;

/// A cheap, cloneable handle on a wiki's tools. See [`Wiki::tools`].
#[derive(Clone)]
pub struct WikiTools {
    wiki: Wiki,
    policy: Policy,
}

impl WikiTools {
    pub(crate) fn new(wiki: Wiki) -> Self {
        Self {
            wiki,
            policy: Policy::agent_default(),
        }
    }

    /// The same tools, limited by `policy` when called.
    pub fn with_policy(mut self, policy: Policy) -> Self {
        self.policy = policy;
        self
    }

    /// The tools this handle's policy lets a caller see.
    pub fn definitions(&self) -> Vec<ToolSpec> {
        catalog::definitions(&self.policy)
    }

    pub async fn call(
        &self,
        ctx: &CallCtx,
        name: &str,
        args: Value,
    ) -> Result<ToolResult, ToolError> {
        if !catalog::is_listed(&self.policy, name) {
            return Err(ToolError::Denied);
        }
        if needs_write(name, &args) && (ctx.access != Access::ReadWrite || !self.policy.allow_write)
        {
            return Err(ToolError::Denied);
        }
        if !args.is_object() {
            return Err(ToolError::InvalidArguments(
                "tool arguments must be a JSON object".into(),
            ));
        }
        if ctx.cancel.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let wiki = self.wiki.clone();
        let name = name.to_owned();
        let limit = ctx
            .budget
            .max_window_chars
            .min(self.policy.max_result_chars);
        let budget = ReadBudget {
            max_window_chars: limit,
            ..ctx.budget
        };
        let task = tokio::task::spawn_blocking(move || {
            write::run(&wiki, &name, &args)
                .or_else(|| read::run(&wiki, &budget, &name, &args))
                .unwrap_or(Err(ToolError::Denied))
        });
        let result = ctx
            .cancel
            .run_until_cancelled(task)
            .await
            .ok_or(ToolError::Cancelled)?
            .map_err(|_| ToolError::Unavailable)??;
        Ok(result.bounded(limit))
    }
}
