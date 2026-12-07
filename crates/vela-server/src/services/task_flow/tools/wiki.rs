use std::sync::Arc;

use ::wiki::{
    Access, CallCtx, Policy, ReadBudget, ToolError as WikiToolError, ToolSpec, Wiki, WikiTools,
    is_read_only, needs_write,
};
use orchestrator::{HostTool, ToolContext, ToolDescriptor, ToolEffect, ToolError, ToolOutcome};
use serde_json::Value;

use super::host_new::{host_tool_err, host_tool_outcome};

pub(crate) fn wiki_host_tools(
    wiki: Wiki,
    writer_agents: &[&str],
    context_limit_tokens: usize,
) -> Vec<Arc<dyn HostTool>> {
    let tools = wiki.tools().with_policy(Policy::agent_default());
    let writer_agents: Arc<[String]> = writer_agents.iter().map(ToString::to_string).collect();
    let budget = ReadBudget::for_context_limit(context_limit_tokens);
    tools
        .definitions()
        .into_iter()
        .map(|spec| {
            Arc::new(WikiHostTool {
                tools: tools.clone(),
                spec,
                writer_agents: Arc::clone(&writer_agents),
                budget,
            }) as Arc<dyn HostTool>
        })
        .collect()
}

struct WikiHostTool {
    tools: WikiTools,
    spec: ToolSpec,
    writer_agents: Arc<[String]>,
    budget: ReadBudget,
}

#[async_trait::async_trait]
impl HostTool for WikiHostTool {
    fn descriptor(&self) -> ToolDescriptor {
        // These mode-dependent tools can write, so recovery must treat them as mutating.
        let read_only = is_read_only(&self.spec.name)
            && !matches!(self.spec.name.as_str(), "wiki_log" | "wiki_schema");
        ToolDescriptor {
            name: self.spec.name.clone(),
            description: self.spec.description.clone(),
            input_schema: self.spec.parameters.clone(),
            effect: if read_only {
                ToolEffect::ReadOnly
            } else {
                ToolEffect::Mutating
            },
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let access = if self.writer_agents.contains(&ctx.scope().agent_id) {
            Access::ReadWrite
        } else {
            Access::ReadOnly
        };
        let mutating = needs_write(&self.spec.name, &args);
        let result = self
            .tools
            .call(
                &CallCtx {
                    access,
                    cancel: ctx.cancel_token().clone(),
                    budget: self.budget,
                },
                &self.spec.name,
                args,
            )
            .await
            .map_err(|error| {
                let code = match error {
                    WikiToolError::Denied => "WIKI_TOOL_DENIED",
                    WikiToolError::Cancelled => "CANCELLED",
                    _ => "WIKI_TOOL_ERROR",
                };
                host_tool_err(code, error.to_string())
            })?;
        let mut metadata = result.metadata;
        if let Some(metadata) = metadata.as_object_mut() {
            if mutating {
                metadata.insert("mutating".into(), Value::Bool(true));
            }
            if result.truncated {
                metadata.insert("truncated".into(), Value::Bool(true));
            }
        }
        Ok(host_tool_outcome(&ctx, result.content, metadata))
    }
}

#[cfg(test)]
#[path = "wiki_tests.rs"]
mod tests;
