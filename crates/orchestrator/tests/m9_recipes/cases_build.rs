//! Declaring recipes on the builder, and starting Tasks from them.
use super::recipes_agent::{TypedAgentStepRecipe, metadata, outline, progress};
use super::recipes_tool::ToolsOnceRecipe;
use super::support::*;
use orchestrator::test_support::ScriptedGateway;
use orchestrator::{
    ConfigReason, ErrorCode, ModelMessage, RecipeDecision, RecipeMetadata, RecipeProgress,
    RecipeStepKind, RecipeValidationError, ScopeFilter, TaskRecipe, validate_recipe_params,
};
use serde_json::{Value, json};
use std::sync::Arc;

/// Takes one required `url` parameter and titles the Task after it.
struct UrlRecipe;

impl TaskRecipe for UrlRecipe {
    fn metadata(&self) -> RecipeMetadata {
        RecipeMetadata {
            params_schema: json!({
                "type":"object",
                "properties":{"url":{"type":"string","format":"uri"}},
                "required":["url"]
            }),
            ..metadata(
                "url_recipe",
                "Needs a url.",
                vec![outline("Read", RecipeStepKind::Tool, &["recipe_read"], &[])],
                3,
            )
        }
    }
    fn validate_params(&self, params: &Value) -> Result<Value, RecipeValidationError> {
        validate_recipe_params(&self.metadata().params_schema, params)
    }
    fn title_for_params(&self, params: &Value) -> Option<String> {
        Some(format!("Read {}", params["url"].as_str()?))
    }
    fn next(&self, _params: &Value, _transcript: &[ModelMessage]) -> RecipeDecision {
        RecipeDecision::Complete("ok".into())
    }
    fn progress(&self, _params: &Value, _transcript: &[ModelMessage]) -> RecipeProgress {
        progress(None)
    }
}

async fn build_reason(recipes: Vec<Arc<dyn TaskRecipe>>) -> ConfigReason {
    let env = Env::new();
    let result = env
        .builder(&ScriptedGateway::new(), recipes, vec![])
        .build()
        .await;
    result
        .err()
        .expect("build must fail")
        .reason()
        .expect("a config reason")
}

#[tokio::test]
async fn build_rejects_recipe_with_unknown_tool() {
    let recipe = Arc::new(ToolsOnceRecipe {
        id: "needs_tool",
        tools: &["no_such_tool"],
        answer: "x",
        max_steps: 3,
    });
    assert_eq!(build_reason(vec![recipe]).await, ConfigReason::UnknownTool);
}

#[tokio::test]
async fn build_rejects_recipe_with_unknown_subagent_and_duplicate_ids() {
    // `recipe_worker` exists; the step names a different sub-agent.
    struct Ghost;
    impl TaskRecipe for Ghost {
        fn metadata(&self) -> RecipeMetadata {
            metadata(
                "ghost",
                "x",
                vec![outline("A", RecipeStepKind::Agent, &[], &["ghost_agent"])],
                3,
            )
        }
        fn validate_params(&self, params: &Value) -> Result<Value, RecipeValidationError> {
            Ok(params.clone())
        }
        fn next(&self, _p: &Value, _t: &[ModelMessage]) -> RecipeDecision {
            RecipeDecision::Complete(String::new())
        }
        fn progress(&self, _p: &Value, _t: &[ModelMessage]) -> RecipeProgress {
            progress(None)
        }
    }
    assert_eq!(
        build_reason(vec![Arc::new(Ghost)]).await,
        ConfigReason::InvalidRecipe
    );
    assert_eq!(
        build_reason(vec![
            Arc::new(TypedAgentStepRecipe),
            Arc::new(TypedAgentStepRecipe)
        ])
        .await,
        ConfigReason::InvalidRecipe
    );
}

#[tokio::test]
async fn recipe_alias_conflict_is_config_error() {
    let env = Env::new();
    let gateway = ScriptedGateway::with_provider("recipe");
    let result = env
        .builder(&gateway, vec![Arc::new(TypedAgentStepRecipe)], vec![])
        .build()
        .await;
    assert_eq!(
        result.err().unwrap().reason(),
        Some(ConfigReason::ProviderRuntimeConflict)
    );
}

#[tokio::test]
async fn invalid_params_are_rejected_with_a_readable_validation_path() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let read = Arc::new(super::tools::RecipeReadTool(Arc::default()));
    let o = env
        .builder(&gw, vec![Arc::new(UrlRecipe)], vec![read])
        .build()
        .await
        .unwrap();

    let error = o
        .tasks()
        .create(recipe_task("url_recipe", json!({"url": "file:///tmp/x"})))
        .await
        .unwrap_err();
    assert_eq!(error.code(), ErrorCode::InvalidInput);
    assert!(
        error.message().starts_with("validation_path=params.url: "),
        "{}",
        error.message()
    );

    let error = o
        .tasks()
        .create(recipe_task("missing", json!({})))
        .await
        .unwrap_err();
    assert_eq!(error.code(), ErrorCode::InvalidInput);

    let mut wrong_root = recipe_task("url_recipe", json!({"url": "https://example.com"}));
    wrong_root.root_agent = Some("daily_root".into());
    assert_eq!(
        o.tasks().create(wrong_root).await.unwrap_err().code(),
        ErrorCode::InvalidInput
    );

    let task = o
        .tasks()
        .create(recipe_task(
            "url_recipe",
            json!({"url": "https://example.com"}),
        ))
        .await
        .unwrap();
    assert_eq!(task.title, "Read https://example.com");
    assert_eq!(task.agent_id, "recipe_url_recipe");
    assert_eq!(task.instructions, r#"{"url":"https://example.com"}"#);
    let detail = o.tasks().detail(&task.id, &ScopeFilter::Any).await.unwrap();
    assert_eq!(
        detail.recipe.unwrap().params,
        json!({"url": "https://example.com"})
    );
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn recipes_are_listed_and_their_roots_are_not_offered_as_task_roots() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let o = env
        .builder(&gw, vec![Arc::new(TypedAgentStepRecipe)], vec![])
        .build()
        .await
        .unwrap();
    let ids: Vec<_> = o
        .tasks()
        .available_recipes()
        .into_iter()
        .map(|r| r.id)
        .collect();
    assert_eq!(ids, vec!["typed_agent_step".to_owned()]);
    let agents: Vec<_> = o
        .tasks()
        .available_agents()
        .into_iter()
        .map(|a| a.agent_id)
        .collect();
    assert_eq!(agents, vec!["daily_root".to_owned()]);
    o.shutdown().await.unwrap();
}
