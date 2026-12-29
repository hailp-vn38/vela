//! Host tools the recipe tests call.
use async_trait::async_trait;
use orchestrator::{HostTool, ToolContext, ToolDescriptor, ToolEffect, ToolError, ToolOutcome};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn descriptor(name: &str, description: &str, effect: ToolEffect) -> ToolDescriptor {
    ToolDescriptor {
        name: name.into(),
        description: description.into(),
        input_schema: json!({"type":"object", "properties":{}}),
        effect,
    }
}

fn outcome(ctx: &ToolContext, content: impl Into<String>) -> ToolOutcome {
    ToolOutcome {
        call_id: ctx.scope().tool_call_id.clone(),
        content: content.into(),
        metadata: Value::Null,
    }
}

pub struct RecipeReadTool(pub Arc<AtomicUsize>);

#[async_trait]
impl HostTool for RecipeReadTool {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor(
            "recipe_read",
            "Read a recipe input once.",
            ToolEffect::ReadOnly,
        )
    }

    async fn execute(&self, ctx: ToolContext, _args: Value) -> Result<ToolOutcome, ToolError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(outcome(&ctx, "read complete"))
    }
}

pub struct RecipeTopicCompletionTool;

#[async_trait]
impl HostTool for RecipeTopicCompletionTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "recipe_topic_selection_complete".into(),
            description: "Complete a typed topic selection.".into(),
            input_schema: json!({
                "type":"object",
                "properties": {
                    "domain":{"type":"string", "minLength":1},
                    "topic":{"type":"string", "pattern":"^[a-z0-9]+(?:-[a-z0-9]+)*$"}
                },
                "required":["domain","topic"],
                "additionalProperties":false
            }),
            effect: ToolEffect::ReadOnly,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        Ok(outcome(&ctx, args.to_string()))
    }
}

/// Ledger shared by the two playlist tools.
#[derive(Default)]
pub struct Ledger {
    pub fetched: Mutex<HashSet<String>>,
    pub remaining_observations: Mutex<Vec<usize>>,
}

pub const VIDEO_IDS: [&str; 4] = ["video-a", "video-b", "video-c", "video-d"];

pub struct PlaylistTool {
    pub name: &'static str,
    pub ledger: Arc<Ledger>,
    /// Bytes of output a fetch produces, enough to force compaction.
    pub fetch_bytes: usize,
}

#[async_trait]
impl HostTool for PlaylistTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            input_schema: json!({"type":"object","properties":{"video_id":{"type":"string"}}}),
            ..descriptor(
                self.name,
                "Playlist ledger and transcript output.",
                ToolEffect::ReadOnly,
            )
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let content = if self.name == "collection_status" {
            let fetched = self.ledger.fetched.lock().unwrap();
            let next: Vec<_> = VIDEO_IDS
                .iter()
                .filter(|id| !fetched.contains(**id))
                .collect();
            self.ledger
                .remaining_observations
                .lock()
                .unwrap()
                .push(next.len());
            let entries = next
                .iter()
                .enumerate()
                .map(|(i, id)| format!("{}. video_id={id} title=Video {id}", i + 1))
                .collect::<Vec<_>>()
                .join("\n");
            format!(
                "TOTAL: {} | REMAINING: {}\nNEXT:\n{entries}",
                VIDEO_IDS.len(),
                next.len()
            )
        } else {
            let video_id = args["video_id"].as_str().ok_or_else(|| ToolError {
                code: "INVALID_ARGS".into(),
                message: "video_id is required".into(),
            })?;
            self.ledger
                .fetched
                .lock()
                .unwrap()
                .insert(video_id.to_owned());
            let line = format!("subtitle line with useful words {video_id}\n");
            format!(
                "TRANSCRIPT {video_id}\n{}",
                line.repeat(self.fetch_bytes / line.len() + 1)
            )
        };
        Ok(outcome(&ctx, content))
    }
}

pub struct SlowBudgetTool(pub Arc<AtomicUsize>);

#[async_trait]
impl HostTool for SlowBudgetTool {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor(
            "slow_budget_tool",
            "Takes the whole voice active-time budget.",
            ToolEffect::ReadOnly,
        )
    }

    async fn execute(&self, ctx: ToolContext, _args: Value) -> Result<ToolOutcome, ToolError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        // Past the 300 s budget: it is counted in whole seconds, so an exact match can miss it.
        tokio::time::sleep(Duration::from_secs(303)).await;
        Ok(outcome(&ctx, "partial collection completed"))
    }
}

/// Waits until the Task is cancelled.
pub struct SlowTool {
    pub name: &'static str,
    pub started: Arc<AtomicUsize>,
    pub stopped: Arc<AtomicUsize>,
}

#[async_trait]
impl HostTool for SlowTool {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor(
            self.name,
            "Wait until the Task is cancelled.",
            ToolEffect::ReadOnly,
        )
    }

    async fn execute(&self, ctx: ToolContext, _args: Value) -> Result<ToolOutcome, ToolError> {
        self.started.fetch_add(1, Ordering::SeqCst);
        ctx.cancel_token().cancelled().await;
        self.stopped.fetch_add(1, Ordering::SeqCst);
        Err(ToolError {
            code: "CANCELLED".into(),
            message: "cancelled by the Task".into(),
        })
    }
}

/// Hangs on its first call, answers on later ones: a tool caught by a restart.
pub struct RecoveryProbeTool {
    pub name: &'static str,
    pub effect: ToolEffect,
    pub calls: Arc<AtomicUsize>,
}

#[async_trait]
impl HostTool for RecoveryProbeTool {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor(self.name, "A probe for Task restart behavior.", self.effect)
    }

    async fn execute(&self, ctx: ToolContext, _args: Value) -> Result<ToolOutcome, ToolError> {
        if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
            std::future::pending::<()>().await;
        }
        Ok(outcome(&ctx, "read done"))
    }
}
