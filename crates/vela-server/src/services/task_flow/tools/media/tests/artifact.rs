use orchestrator::test_support::ScriptedGateway;
use serde_json::json;

use super::{media_tools, run_script};

#[tokio::test]
async fn artifact_create_publishes_text_and_hex_payloads() {
    let gw = ScriptedGateway::with_provider("test");
    gw.push_tool_calls(
        "",
        vec![
            (
                "a",
                "artifact_create",
                json!({"filename": "metrics.json", "mime_type": "application/json", "content": "{\"k\":1}"}),
            ),
            (
                "b",
                "artifact_create",
                json!({"filename": "blob.bin", "mime_type": "application/octet-stream", "hex_bytes": "00ff10", "role": "intermediate"}),
            ),
        ],
    );
    gw.push_text("done");
    let results = run_script(gw, media_tools()).await;
    let texts: Vec<&str> = results
        .iter()
        .filter(|(n, _)| n == "artifact_create")
        .map(|(_, t)| t.as_str())
        .collect();
    assert!(
        texts
            .iter()
            .any(|t| t.contains("'metrics.json'") && t.contains("bytes=7"))
    );
    assert!(
        texts
            .iter()
            .any(|t| t.contains("'blob.bin'") && t.contains("bytes=3"))
    );
}

#[tokio::test]
async fn artifact_create_rejects_missing_payload_and_bad_hex() {
    let gw = ScriptedGateway::with_provider("test");
    gw.push_tool_calls(
        "",
        vec![(
            "a",
            "artifact_create",
            json!({"filename": "x.txt", "mime_type": "text/plain"}),
        )],
    );
    gw.push_tool_calls(
        "",
        vec![(
            "b",
            "artifact_create",
            json!({"filename": "y.bin", "mime_type": "application/octet-stream", "hex_bytes": "abc"}),
        )],
    );
    gw.push_text("done");
    let results = run_script(gw, media_tools()).await;
    let all = results
        .iter()
        .map(|(_, t)| t.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(all.contains("INVALID_ARGUMENT"));
    assert!(all.contains("Either 'content' or 'hex_bytes' must be provided"));
    assert!(all.contains("hex_bytes length must be even"));
}
