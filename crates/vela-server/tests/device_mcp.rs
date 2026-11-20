use serde_json::json;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};
use vela_server::tools::device_mcp::{
    DiscoveredTool, McpIncoming, McpOutgoing, McpRequestId, parse_incoming, sanitize_tool_name,
    visible_tools,
};

#[path = "support/admin_auth.rs"]
mod admin_auth;

// Shared by the tool_round_executor and device_mcp binaries; each uses only part of it.
#[allow(dead_code, unused_imports)]
#[path = "tool_round_executor/harness.rs"]
mod harness;

use harness::{
    ExternalScript, ExternalServer, LlmToolsConfig, Observed, Peer, Round, ScriptedLlm, Voice,
    config, database_url, external_tool, seed_reviewed, start,
};

const DEVICE_TIMEOUT_CODE: &str = "device_tool_timeout";

async fn device_scenario(
    rounds: Vec<Round>,
    device_call_timeout_ms: u64,
    execution_budget_ms: u64,
    replies: Vec<Option<serde_json::Value>>,
) -> (Peer, Arc<Mutex<Observed>>, Voice, ExternalServer) {
    let external =
        ExternalServer::start(ExternalScript::with_tools(vec![external_tool("Forecast")])).await;
    let (llm, observed) = ScriptedLlm::new(rounds);
    let url = database_url();
    let mut cfg = config(
        url.clone(),
        LlmToolsConfig {
            execution_budget_ms,
            ..Default::default()
        },
    );
    cfg.mcp.call_timeout_ms = device_call_timeout_ms;
    let voice = start(cfg, llm).await;
    seed_reviewed(&voice.base, &url, &external.url).await;
    let mut peer = Peer::open(&voice.base).await;
    peer.device_call_responses = VecDeque::from(replies);
    peer.run_turn().await;
    (peer, observed, voice, external)
}

fn device_result_text(text: &str, is_error: bool) -> serde_json::Value {
    json!({
        "isError": is_error,
        "content": [{"type":"text", "text":text}]
    })
}

fn tool_pairs(
    observed: &Arc<Mutex<Observed>>,
    request_index: usize,
) -> Vec<(String, serde_json::Value)> {
    let observed = observed
        .lock()
        .expect("the observation mailbox is not poisoned");
    observed.requests[request_index]
        .iter()
        .filter_map(|message| match message {
            vela_server::providers::llm::ChatMessage::ToolResult {
                tool_call_id,
                content,
            } => Some((
                tool_call_id.clone(),
                serde_json::from_str(content).expect("ToolResult is valid JSON"),
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn sanitizer_is_stable_and_collision_rejects_the_whole_catalog() {
    assert_eq!(sanitize_tool_name("test.set_value"), "test_set_value");
    let visible = visible_tools(vec![
        DiscoveredTool {
            original_name: "a.b".into(),
            description: String::new(),
            input_schema: json!({}),
        },
        DiscoveredTool {
            original_name: "a_b".into(),
            description: String::new(),
            input_schema: json!({}),
        },
        DiscoveredTool {
            original_name: "test.echo".into(),
            description: String::new(),
            input_schema: json!({}),
        },
    ]);
    assert!(visible.is_none());
}

#[test]
fn discovered_tools_include_formerly_denied_names() {
    let visible = visible_tools(vec![
        DiscoveredTool {
            original_name: "test.echo".into(),
            description: String::new(),
            input_schema: json!({}),
        },
        DiscoveredTool {
            original_name: "self.reboot".into(),
            description: String::new(),
            input_schema: json!({}),
        },
    ]);

    let visible = visible.expect("unique catalog is visible");
    assert_eq!(visible.len(), 2);
    assert!(
        visible
            .iter()
            .any(|tool| tool.original_name == "self.reboot")
    );
}

#[test]
fn duplicate_original_name_rejects_the_whole_catalog() {
    let tool = DiscoveredTool {
        original_name: "test.echo".into(),
        description: String::new(),
        input_schema: json!({}),
    };
    assert!(visible_tools(vec![tool.clone(), tool]).is_none());
}

#[test]
fn json_rpc_parser_rejects_invalid_ids_and_preserves_numeric_correlation() {
    assert_eq!(
        parse_incoming(json!({"jsonrpc":"2.0", "id": 7, "result": {}})),
        Some(McpIncoming::Result {
            id: McpRequestId(7),
            result: json!({})
        })
    );
    assert!(parse_incoming(json!({"jsonrpc":"2.0", "id": "7", "result": {}})).is_none());
}

#[test]
fn tools_call_uses_original_device_name_and_object_arguments() {
    let payload = McpOutgoing::ToolsCall {
        id: McpRequestId(42),
        name: "test.set_value".into(),
        arguments: serde_json::Map::from_iter([(String::from("value"), json!(50))]),
    }
    .payload();
    assert_eq!(payload["id"], 42);
    assert_eq!(payload["params"]["name"], "test.set_value");
    assert_eq!(payload["params"]["arguments"], json!({"value":50}));
}

#[tokio::test]
async fn d1_device_text_result_is_nfc_normalized_and_control_filtered() {
    let (mut peer, observed, _voice, _external) = device_scenario(
        vec![
            Round::ToolCalls(vec![("call-1", harness::DEVICE_LLM_NAME, json!({}))]),
            Round::Text("heard"),
        ],
        3_000,
        10_000,
        vec![Some(device_result_text("e\u{301}\u{0000}\u{202e}x", false))],
    )
    .await;
    peer.wait_for_turn_end().await;

    let pairs = tool_pairs(&observed, 1);
    assert_eq!(pairs.len(), 1);
    assert_eq!(pairs[0].0, "call-1");
    assert_eq!(pairs[0].1["ok"], true);
    assert_eq!(pairs[0].1["content"], "éx");
    assert_eq!(pairs[0].1["truncated"], false);
}

#[tokio::test]
async fn d2_device_action_response_is_delivered_directly() {
    let (mut peer, observed, _voice, _external) = device_scenario(
        vec![Round::ToolCalls(vec![(
            "call-1",
            harness::DEVICE_LLM_NAME,
            json!({}),
        )])],
        3_000,
        10_000,
        vec![Some(device_result_text(
            r#"{"action":"RESPONSE","response":"x"}"#,
            false,
        ))],
    )
    .await;
    peer.wait_for_turn_end().await;

    assert!(peer.direct_spoken.iter().any(|text| text == "x"));
    assert!(peer.spoken.is_empty());
    assert_eq!(
        observed
            .lock()
            .expect("the observation mailbox is not poisoned")
            .requests
            .len(),
        1,
        "a Device RESPONSE is spoken directly without an LLM continuation"
    );
}

#[tokio::test]
async fn d3_device_photo_data_is_redacted_before_tool_history() {
    let payload = json!({"photo_data":"private-image-bytes","label":"front"}).to_string();
    let (mut peer, observed, _voice, _external) = device_scenario(
        vec![
            Round::ToolCalls(vec![("call-1", harness::DEVICE_LLM_NAME, json!({}))]),
            Round::Text("seen"),
        ],
        3_000,
        10_000,
        vec![Some(device_result_text(&payload, false))],
    )
    .await;
    peer.wait_for_turn_end().await;

    let pairs = tool_pairs(&observed, 1);
    assert_eq!(pairs.len(), 1);
    let redacted: serde_json::Value = serde_json::from_str(pairs[0].1["content"].as_str().unwrap())
        .expect("redacted Device JSON remains valid");
    assert_eq!(redacted, json!({"label":"front"}));
    assert!(!pairs[0].1.to_string().contains("private-image-bytes"));
}

#[tokio::test]
async fn d4_device_timeout_is_a_tool_failure_and_the_round_continues() {
    let (mut peer, observed, _voice, _external) = device_scenario(
        vec![
            Round::ToolCalls(vec![
                ("call-1", harness::DEVICE_LLM_NAME, json!({})),
                ("call-2", harness::DEVICE_LLM_NAME, json!({})),
            ]),
            Round::Text("continued"),
        ],
        300,
        10_000,
        vec![None, Some(device_result_text("second result", false))],
    )
    .await;
    peer.wait_for_turn_end().await;

    assert_eq!(peer.device_calls.len(), 2);
    let pairs = tool_pairs(&observed, 1);
    assert_eq!(
        pairs.iter().map(|pair| pair.0.as_str()).collect::<Vec<_>>(),
        ["call-1", "call-2"]
    );
    assert_eq!(pairs[0].1["ok"], false);
    assert_eq!(pairs[0].1["code"], DEVICE_TIMEOUT_CODE);
    assert_eq!(pairs[1].1["ok"], true);
}

#[tokio::test]
async fn d5_device_call_uses_the_remaining_turn_budget_before_call_timeout() {
    let (mut peer, observed, _voice, _external) = device_scenario(
        vec![
            Round::ToolCalls(vec![("call-1", harness::DEVICE_LLM_NAME, json!({}))]),
            Round::Text("must not be reached"),
        ],
        3_000,
        250,
        vec![None],
    )
    .await;
    peer.wait_for_device_calls(1).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    peer.answer_pending_device_call(device_result_text("late", false))
        .await;
    peer.pump(Duration::from_millis(500)).await;

    assert_eq!(
        observed
            .lock()
            .expect("the observation mailbox is not poisoned")
            .requests
            .len(),
        1,
        "the turn budget expired before the device call timeout, so the late response cannot restart the LLM"
    );
}

#[tokio::test]
async fn d6_cancelled_device_call_discards_a_late_response() {
    let (mut peer, observed, _voice, _external) = device_scenario(
        vec![
            Round::ToolCalls(vec![("call-1", harness::DEVICE_LLM_NAME, json!({}))]),
            Round::Text("must not be reached"),
        ],
        5_000,
        10_000,
        vec![None],
    )
    .await;
    peer.wait_for_device_calls(1).await;
    peer.abort().await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    peer.answer_pending_device_call(device_result_text("late after abort", false))
        .await;
    peer.pump(Duration::from_millis(500)).await;

    assert_eq!(peer.device_calls.len(), 1);
    assert_eq!(
        observed
            .lock()
            .expect("the observation mailbox is not poisoned")
            .requests
            .len(),
        1,
        "a cancelled Device response does not restart the LLM"
    );
    assert!(peer.spoken.is_empty());
}

#[tokio::test]
async fn d8_device_is_error_becomes_device_tool_error_and_round_continues() {
    let (mut peer, observed, _voice, _external) = device_scenario(
        vec![
            Round::ToolCalls(vec![("call-1", harness::DEVICE_LLM_NAME, json!({}))]),
            Round::Text("handled"),
        ],
        3_000,
        10_000,
        vec![Some(device_result_text("remote failure", true))],
    )
    .await;
    peer.wait_for_turn_end().await;

    let pairs = tool_pairs(&observed, 1);
    assert_eq!(pairs.len(), 1);
    assert_eq!(pairs[0].1["ok"], false);
    assert_eq!(pairs[0].1["code"], "device_tool_error");
    assert_eq!(pairs[0].1["content"], "remote failure");
    assert!(peer.turn_closed, "the failure does not stop the tool round");
}

#[tokio::test]
async fn d9_device_calls_run_sequentially_and_keep_their_result_indices() {
    let (mut peer, observed, _voice, _external) = device_scenario(
        vec![
            Round::ToolCalls(vec![
                ("call-1", harness::DEVICE_LLM_NAME, json!({"index":1})),
                ("call-2", harness::DEVICE_LLM_NAME, json!({"index":2})),
            ]),
            Round::Text("both handled"),
        ],
        3_000,
        10_000,
        vec![
            Some(device_result_text("first response", false)),
            Some(device_result_text("second response", false)),
        ],
    )
    .await;
    peer.wait_for_turn_end().await;

    assert_eq!(peer.device_calls.len(), 2);
    assert_eq!(peer.device_calls[0].arguments, json!({"index":1}));
    assert_eq!(peer.device_calls[1].arguments, json!({"index":2}));
    let pairs = tool_pairs(&observed, 1);
    assert_eq!(
        pairs.iter().map(|pair| pair.0.as_str()).collect::<Vec<_>>(),
        ["call-1", "call-2"]
    );
    assert_eq!(pairs[0].1["content"], "first response");
    assert_eq!(pairs[1].1["content"], "second response");
}
