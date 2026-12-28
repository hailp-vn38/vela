use super::*;
use crate::{ModelGateway, ModelRequest, ModelRole, ModelUsage};
use serde_json::json;
use std::collections::HashSet;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

struct OneCallRecipe {
    outline: Vec<RecipeStepOutline>,
    version: u32,
}

impl OneCallRecipe {
    fn tool_step() -> Self {
        Self {
            version: 1,
            outline: vec![RecipeStepOutline {
                title: "List videos".into(),
                kind: RecipeStepKind::Tool,
                repeat: false,
                host_tools: vec!["yt_list_playlist".into()],
                sub_agents: vec![],
            }],
        }
    }

    fn agent_step() -> Self {
        Self {
            version: 1,
            outline: vec![RecipeStepOutline {
                title: "Classify".into(),
                kind: RecipeStepKind::Agent,
                repeat: false,
                host_tools: vec![],
                sub_agents: vec!["video_classifier".into()],
            }],
        }
    }
}

impl TaskRecipe for OneCallRecipe {
    fn metadata(&self) -> RecipeMetadata {
        RecipeMetadata {
            id: "playlist_sources".into(),
            version: self.version,
            title: "Playlist".into(),
            description: "Collect playlist".into(),
            params_schema: json!({"type":"object","properties":{"url":{"type":"string","format":"uri"}},"required":["url"]}),
            outline: self.outline.clone(),
            max_steps: 4,
        }
    }
    fn validate_params(&self, params: &Value) -> Result<Value, RecipeValidationError> {
        validate_recipe_params(&self.metadata().params_schema, params)
    }
    fn next(&self, _params: &Value, transcript: &[ModelMessage]) -> RecipeDecision {
        if transcript.iter().any(|m| m.role == ModelRole::Tool) {
            RecipeDecision::Complete("done".into())
        } else {
            RecipeDecision::ToolCalls(vec![ModelToolCall {
                id: "step-1".into(),
                name: "yt_list_playlist".into(),
                arguments: json!({"url":"https://example.com/list"}),
                signature: None,
            }])
        }
    }
    fn progress(&self, _params: &Value, _transcript: &[ModelMessage]) -> RecipeProgress {
        RecipeProgress {
            current_step: Some(0),
            completed_steps: vec![],
            completed_items: None,
            total_items: None,
            summary: None,
            stop_reason: None,
            failed_step: None,
        }
    }
}

fn request(model_id: &str, text: &str) -> ModelRequest {
    ModelRequest {
        provider_id: "recipe".into(),
        model_id: model_id.into(),
        system: String::new(),
        messages: vec![ModelMessage::text(ModelRole::User, text)],
        tools: vec![],
        params: Default::default(),
        limits: Default::default(),
    }
}

fn runtime(recipe: OneCallRecipe) -> RecipeProviderRuntime {
    let set = RecipeSet::new(vec![Arc::new(recipe)], 1_000_000).unwrap();
    RecipeProviderRuntime::new(Arc::new(set))
}

#[tokio::test]
async fn recipe_runtime_turns_a_pure_decision_into_zero_usage_tool_calls() {
    let rt = runtime(OneCallRecipe::tool_step());
    let sink = |_event| {};
    let response = rt
        .complete(
            &request(
                "playlist_sources@1",
                r#"{"url":"https://example.com/list"}"#,
            ),
            &CancellationToken::new(),
            &sink,
        )
        .await
        .unwrap();
    assert_eq!(response.tool_calls.len(), 1);
    assert_eq!(response.tool_calls[0].name, "yt_list_playlist");
    assert_eq!(response.usage, Some(ModelUsage::new(0, 0)));
}

#[tokio::test]
async fn recipe_runtime_fails_permanently_when_the_pinned_version_is_missing() {
    let rt = runtime(OneCallRecipe::tool_step());
    let sink = |_event| {};
    let error = rt
        .complete(
            &request("playlist_sources@2", "{}"),
            &CancellationToken::new(),
            &sink,
        )
        .await
        .unwrap_err();
    assert_eq!(error.code(), "RECIPE_VERSION_UNAVAILABLE");
}

#[tokio::test]
async fn recipe_runtime_answers_a_compaction_summary_without_reading_params() {
    let rt = runtime(OneCallRecipe::tool_step());
    let sink = |_event| {};
    let mut summary = request("playlist_sources@1", "not json");
    summary.system = crate::run::SUMMARY_SYSTEM.to_owned();
    let response = rt
        .complete(&summary, &CancellationToken::new(), &sink)
        .await
        .unwrap();
    assert!(response.tool_calls.is_empty());
    assert!(!response.text.is_empty());
}

#[test]
fn recipe_parameter_validation_applies_uri_and_defaults() {
    let err = OneCallRecipe::tool_step()
        .validate_params(&json!({"url":"file:///tmp/list"}))
        .unwrap_err();
    assert_eq!(err.validation_path, "params.url");
}

#[test]
fn recipe_schema_rejects_types_outside_the_supported_subset_at_registration() {
    let err = validate_recipe_schema(&json!({
        "type": "object",
        "properties": {"payload": {"type": "object"}}
    }))
    .unwrap_err();
    assert_eq!(err.validation_path, "params_schema.properties.payload.type");
}

#[test]
fn references_reject_missing_host_tools_and_subagents() {
    let none = HashSet::new();
    let tool = RecipeSet::new(vec![Arc::new(OneCallRecipe::tool_step())], 1000).unwrap();
    let error = tool.validate_references(&none, &none).unwrap_err();
    assert!(
        error
            .message()
            .contains("outline[0].host_tools.yt_list_playlist")
    );

    let agent = RecipeSet::new(vec![Arc::new(OneCallRecipe::agent_step())], 1000).unwrap();
    let error = agent.validate_references(&none, &none).unwrap_err();
    assert!(
        error
            .message()
            .contains("outline[0].sub_agents.video_classifier")
    );
}

#[test]
fn root_agent_of_an_agent_step_may_delegate_only_to_its_sub_agents() {
    let set = RecipeSet::new(vec![Arc::new(OneCallRecipe::agent_step())], 1000).unwrap();
    let root = &set.root_agents()[0];
    assert_eq!(root.id, "recipe_playlist_sources");
    assert!(set::is_recipe_root_agent(&root.id));
    assert!(!set::is_recipe_root_agent("daily_root"));
    assert_eq!(root.model_id, "playlist_sources@1");
    assert_eq!(root.allowed_tools, vec!["subagent".to_owned()]);
    assert_eq!(
        root.allowed_subagents,
        Some(vec!["video_classifier".to_owned()])
    );
}
