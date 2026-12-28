//! Recipes with a delegated agent step.
use orchestrator::{
    ModelMessage, ModelRole, ModelToolCall, RecipeDecision, RecipeMetadata, RecipeProgress,
    RecipeStepKind, RecipeStepOutline, RecipeValidationError, TaskRecipe,
};
use serde_json::{Value, json};

pub fn progress(current_step: Option<usize>) -> RecipeProgress {
    RecipeProgress {
        current_step,
        completed_steps: vec![],
        completed_items: None,
        total_items: None,
        summary: None,
        stop_reason: None,
        failed_step: None,
    }
}

pub fn outline(
    title: &str,
    kind: RecipeStepKind,
    tools: &[&str],
    agents: &[&str],
) -> RecipeStepOutline {
    RecipeStepOutline {
        title: title.into(),
        kind,
        repeat: false,
        host_tools: tools.iter().map(|t| (*t).to_owned()).collect(),
        sub_agents: agents.iter().map(|a| (*a).to_owned()).collect(),
    }
}

pub fn metadata(
    id: &str,
    description: &str,
    outline: Vec<RecipeStepOutline>,
    max_steps: u32,
) -> RecipeMetadata {
    RecipeMetadata {
        id: id.into(),
        version: 1,
        title: id.replace('_', " "),
        description: description.into(),
        params_schema: json!({"type":"object", "properties":{}}),
        outline,
        max_steps,
    }
}

/// A tool step followed by a delegated agent step.
pub struct RetryRecipe;

impl TaskRecipe for RetryRecipe {
    fn metadata(&self) -> RecipeMetadata {
        metadata(
            "retry_recipe",
            "A tool step followed by a delegated agent step.",
            vec![
                outline("Read input", RecipeStepKind::Tool, &["recipe_read"], &[]),
                outline(
                    "Analyze input",
                    RecipeStepKind::Agent,
                    &[],
                    &["recipe_worker"],
                ),
            ],
            5,
        )
    }

    fn validate_params(&self, params: &Value) -> Result<Value, RecipeValidationError> {
        Ok(params.clone())
    }

    fn next(&self, _params: &Value, transcript: &[ModelMessage]) -> RecipeDecision {
        match transcript
            .iter()
            .filter(|m| m.role == ModelRole::Tool)
            .count()
        {
            0 => RecipeDecision::ToolCalls(vec![ModelToolCall {
                id: "read_input".into(),
                name: "recipe_read".into(),
                arguments: json!({}),
                signature: None,
            }]),
            1 => RecipeDecision::ToolCalls(vec![ModelToolCall {
                id: "analyze_input".into(),
                name: "subagent".into(),
                arguments: json!({
                    "agent": "recipe_worker",
                    "description": "Analyze the recipe input",
                    "prompt": "Analyze the already-read input."
                }),
                signature: None,
            }]),
            _ => RecipeDecision::Complete("recipe complete".into()),
        }
    }

    fn progress(&self, _params: &Value, _transcript: &[ModelMessage]) -> RecipeProgress {
        progress(None)
    }
}

/// One agent step whose typed output is checked by the recipe; one correction is allowed.
pub struct TypedAgentStepRecipe;

impl TypedAgentStepRecipe {
    const AGENT: &'static str = "recipe_worker";

    fn results(transcript: &[ModelMessage]) -> Vec<&ModelMessage> {
        transcript
            .iter()
            .flat_map(|m| m.tool_calls.iter())
            .filter(|call| call.name == "subagent" && call.arguments["agent"] == Self::AGENT)
            .filter_map(|call| {
                transcript.iter().find(|r| {
                    r.role == ModelRole::Tool && r.tool_call_id.as_deref() == Some(&call.id)
                })
            })
            .collect()
    }

    fn accepted(result: &ModelMessage) -> bool {
        let text = result.text.trim();
        let (Some(start), Some(end)) = (text.find('>'), text.rfind("</subagent>")) else {
            return false;
        };
        let Ok(output) = serde_json::from_str::<Value>(text[start + 1..end].trim()) else {
            return false;
        };
        let topic = output["topic"].as_str().unwrap_or_default();
        output["domain"]
            .as_str()
            .is_some_and(|d| !d.trim().is_empty())
            && !topic.is_empty()
            && !topic.starts_with('-')
            && !topic.ends_with('-')
            && topic
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    }
}

impl TaskRecipe for TypedAgentStepRecipe {
    fn metadata(&self) -> RecipeMetadata {
        metadata(
            "typed_agent_step",
            "Selects a typed topic through a delegated sub-agent.",
            vec![outline(
                "Select topic",
                RecipeStepKind::Agent,
                &[],
                &[Self::AGENT],
            )],
            5,
        )
    }

    fn validate_params(&self, params: &Value) -> Result<Value, RecipeValidationError> {
        Ok(params.clone())
    }

    fn next(&self, _params: &Value, transcript: &[ModelMessage]) -> RecipeDecision {
        let results = Self::results(transcript);
        let Some(last) = results.last() else {
            return RecipeDecision::ToolCalls(vec![ModelToolCall {
                id: "typed-step-start".into(),
                name: "subagent".into(),
                arguments: json!({
                    "agent": Self::AGENT,
                    "description": "Select a Wiki topic",
                    "prompt": "Use recipe_topic_selection_complete with domain and topic, then return its canonical JSON output as the entire final response."
                }),
                signature: None,
            }]);
        };
        if Self::accepted(last) {
            return RecipeDecision::Complete("typed output accepted".into());
        }
        if results.len() >= 2 {
            return RecipeDecision::Failed {
                stop_reason: "RECIPE_STEP_FAILED: INVALID_AGENT_STEP_OUTPUT".into(),
                failed_step: 0,
            };
        }
        let session_id = last
            .text
            .split_once("sessionID=\"")
            .and_then(|(_, rest)| rest.split_once('"').map(|(sid, _)| sid))
            .unwrap_or_default();
        RecipeDecision::ToolCalls(vec![ModelToolCall {
            id: "typed-step-resume".into(),
            name: "subagent".into(),
            arguments: json!({
                "agent": Self::AGENT,
                "description": "Correct the topic selection",
                "session_id": session_id,
                "prompt": "Typed diagnosis: INVALID_AGENT_STEP_OUTPUT. Return one exact JSON object with string fields domain and topic, where topic is a lowercase kebab-case slug."
            }),
            signature: None,
        }])
    }

    fn progress(&self, _params: &Value, _transcript: &[ModelMessage]) -> RecipeProgress {
        progress(Some(0))
    }
}
