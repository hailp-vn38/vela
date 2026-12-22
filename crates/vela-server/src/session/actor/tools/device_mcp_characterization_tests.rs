use super::*;
use crate::{
    providers::llm::{ChatMessage, ToolCall},
    tools::device_mcp::LlmVisibleTool,
};
use std::time::Duration;

const DEVICE_UNAVAILABLE_CODE: &str = "device_tool_unavailable";

/// A previously admitted Device route can be replayed before the link becomes ready. The actor
/// returns the existing bounded unavailable code without sending a request to the device.
#[tokio::test]
async fn d7_admitted_device_call_before_discovery_is_unavailable() {
    let mut actor = tests::session_with_external_mcp(Default::default());
    actor.mcp.visible.push(LlmVisibleTool {
        llm_name: "self_lamp_on".into(),
        original_name: "self.lamp.on".into(),
        description: "turn on the lamp".into(),
        input_schema: serde_json::json!({"type":"object"}),
    });
    actor.mcp.ready = false;
    actor.mcp.failed = false;
    actor.rebuild_tool_catalog();

    actor.turn = None;
    actor
        .begin_active_turn()
        .expect("the fixture admits one turn");
    actor
        .commit_user_text("device route characterization".into())
        .expect("the fixture admits the user turn");
    actor.start_tool_batch(vec![ToolCall {
        id: "call-before-discovery".into(),
        name: "self_lamp_on".into(),
        arguments: serde_json::json!({}),
        signature: None,
    }]);

    tokio::time::timeout(Duration::from_secs(1), async {
        while actor.tool_batch.is_some() {
            actor.drain_async_call_completions();
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the unavailable Device call completes synchronously");

    let result = actor
        .llm_messages
        .iter()
        .rev()
        .find_map(|message| match message {
            ChatMessage::ToolResult { content, .. } => {
                Some(serde_json::from_str::<serde_json::Value>(content).unwrap())
            }
            _ => None,
        })
        .expect("the actor records one ToolResult");
    assert_eq!(result["ok"], false);
    assert_eq!(result["code"], DEVICE_UNAVAILABLE_CODE);
    assert_eq!(
        actor.mcp.pending_count(),
        0,
        "no Device MCP request was sent"
    );
}

/// Without an active turn the Device request is never sent: `send_turn_control` refuses it before
/// `spawn_tool_call` could report the call as unavailable, so a device can't run a side effect for
/// a call the session already gave up on.
#[tokio::test]
async fn d8_device_call_without_an_active_turn_sends_nothing() {
    let mut actor = tests::session_with_external_mcp(Default::default());
    let (tx, mut rx) = mpsc::channel(16);
    actor.control_tx = tx;
    actor.mcp.ready = true;
    actor.turn = None;

    actor.dispatch_device_mcp_tool(
        ToolCall {
            id: "call-without-turn".into(),
            name: "self_lamp_on".into(),
            arguments: serde_json::json!({}),
            signature: None,
        },
        LlmVisibleTool {
            llm_name: "self_lamp_on".into(),
            original_name: "self.lamp.on".into(),
            description: "turn on the lamp".into(),
            input_schema: serde_json::json!({"type":"object"}),
        },
        Duration::from_secs(1),
    );

    assert_eq!(actor.mcp.pending_count(), 0, "no request stays correlated");
    while let Ok(message) = rx.try_recv() {
        if let OutboundMessage::TurnText { text, .. } | OutboundMessage::Text(text) = &message {
            assert!(
                !text.contains("tools/call"),
                "no Device MCP tools/call left the server"
            );
        }
    }
}
