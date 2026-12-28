use llm_types::{ChatMessage, LlmRequest, ToolDefinition};
use serde_json::{Value, json};

use super::{build_responses_body, normalize_codex_model, session_id, supported_effort};
use crate::{GatewayVendor, gateway::CallOptions};

fn body(model: &str, effort: Option<&str>) -> Value {
    let mut request = LlmRequest::text_turn("hello".to_owned());
    request.messages.insert(
        0,
        ChatMessage::System {
            content: "Do the task".to_owned(),
        },
    );
    request.tools = vec![ToolDefinition {
        name: "run".to_owned(),
        description: "Runs".to_owned(),
        parameters: json!({ "type": "object", "properties": { "a": { "type": "array", "uniqueItems": true } } }),
    }];
    let options = CallOptions {
        bound_vendor: GatewayVendor::OpenaiCodex,
        model: model.to_owned(),
        base_url: None,
        max_tokens: Some(512),
        temperature_percent: Some(70),
        reasoning_effort: effort.map(str::to_owned),
    };
    let (model, model_effort) = normalize_codex_model(model);
    build_responses_body(
        &model,
        model_effort.as_deref(),
        "session",
        &options,
        &request,
        None,
    )
}

fn tools() -> Value {
    json!([{
        "type": "function",
        "name": "run",
        "description": "Runs",
        "parameters": { "type": "object", "properties": { "a": { "type": "array" } } },
    }])
}

fn user_turn() -> Value {
    json!({ "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "hello" }] })
}

#[test]
fn regular_models_send_tools_and_instructions_as_fields() {
    assert_eq!(
        body("gpt-5.6-terra", None),
        json!({
            "model": "gpt-5.6-terra",
            "instructions": "Do the task",
            "input": [user_turn()],
            "tools": tools(),
            "stream": true,
            "store": false,
            "prompt_cache_key": "session",
            "reasoning": { "effort": "low", "summary": "auto" },
            "include": ["reasoning.encrypted_content"],
        })
    );
}

#[test]
fn lite_models_send_tools_and_instructions_as_input() {
    assert_eq!(
        body("gpt-6-sol[1m]", None),
        json!({
            "model": "gpt-6-sol",
            "instructions": "",
            "input": [
                { "type": "additional_tools", "role": "developer", "tools": tools() },
                { "type": "message", "role": "developer", "content": [{ "type": "input_text", "text": "Do the task" }] },
                user_turn(),
            ],
            "tools": null,
            "tool_choice": "auto",
            "parallel_tool_calls": false,
            "stream": true,
            "store": false,
            "prompt_cache_key": "session",
            "reasoning": { "effort": "medium", "context": "all_turns" },
            "include": ["reasoning.encrypted_content"],
        })
    );
}

#[test]
fn disabled_reasoning_asks_for_no_encrypted_content() {
    let body = body("gpt-5.6-terra", Some("none"));
    assert_eq!(body["reasoning"]["effort"], "none");
    assert!(body.get("include").is_none());
}

#[test]
fn effort_is_mapped_to_what_the_model_accepts() {
    for (model, effort, expected) in [
        ("gpt-6-luna", "none", "low"),
        ("gpt-6-luna", "minimal", "low"),
        ("gpt-6.1-terra", "ultra", "max"),
        ("gpt-6-astra", "none", "none"),
        ("gpt-5.6-sol", "ultra", "ultra"),
        ("gpt-5.6-luna", "ultra", "max"),
        ("gpt-reserve", "max", "xhigh"),
        ("gpt-reserve", "high", "high"),
    ] {
        assert_eq!(
            supported_effort(model, effort),
            expected,
            "{model} {effort}"
        );
    }
}

#[test]
fn session_id_follows_the_conversation() {
    let turn = |answer: &str| {
        vec![ChatMessage::AssistantText {
            content: answer.to_owned(),
        }]
    };
    let id = session_id("acc", &turn(&"a".repeat(60)));
    assert!(uuid::Uuid::parse_str(&id[..36]).is_ok());
    assert!(id[36..].parse::<u64>().is_ok());
    assert_eq!(id, session_id("acc", &turn(&"a".repeat(70))));
    assert_ne!(id, session_id("acc", &turn(&"b".repeat(60))));
    assert_ne!(id, session_id("other", &turn(&"a".repeat(60))));
}
