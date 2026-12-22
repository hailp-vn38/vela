#![allow(unused_imports)]
use super::cases1::*;
use super::cases3::*;
use super::cases4::*;
use super::cases5::*;
use super::cases6::*;
use super::cases7::*;
use super::cases8::*;
use super::cases9::*;
use super::cases10::*;
use super::support::*;

#[tokio::test]
pub async fn at40_tool_b_reads_tool_a_artifact_and_enforces_scope_and_integrity() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let hidden_target = Arc::new(Mutex::new(String::new()));

    // Bước 1: Root gọi `produce_artifact` (streaming = true) tạo artifact A.
    gw.push_tool_calls(
        "",
        vec![(
            "call-produce-a",
            "produce_artifact",
            json!({
                "name": "report.md",
                "body": "Hello from Tool A!\nLine 2.",
                "streaming": true
            }),
        )],
    );
    // Bước 2: Sau khi có kết quả Tool A, Root trích artifact_id từ tool output và truyền
    // sang `consume_artifact` (Tool B).
    let captured_art_id = Arc::new(Mutex::new(String::new()));
    let captured_clone = captured_art_id.clone();
    gw.push_with(move |req: &ModelRequest| {
        let last_tool = req
            .messages
            .iter()
            .rev()
            .find(|m| m.role == ModelRole::Tool)
            .expect("tool output from produce_artifact");
        let art_id = last_tool
            .text
            .split("created artifact ")
            .nth(1)
            .unwrap()
            .trim()
            .to_string();
        *captured_clone.lock().unwrap() = art_id.clone();
        ModelResponse {
            text: String::new(),
            finish_reason: "tool_use".into(),
            tool_calls: vec![ModelToolCall {
                id: "call-consume-b".into(),
                name: "consume_artifact".into(),
                arguments: json!({ "artifact_id": art_id }),
                signature: None,
            }],
            usage: None,
        }
    });
    // Bước 3: Root gọi `sneaky_read` KHÔNG truyền artifact_id trong arguments -> phải bị từ chối
    // dù đang ở trong cùng session!
    let hidden_clone = hidden_target.clone();
    let captured_for_sneaky = captured_art_id.clone();
    gw.push_with(move |_req: &ModelRequest| {
        *hidden_clone.lock().unwrap() = captured_for_sneaky.lock().unwrap().clone();
        ModelResponse {
            text: String::new(),
            finish_reason: "tool_use".into(),
            tool_calls: vec![ModelToolCall {
                id: "call-sneaky".into(),
                name: "sneaky_read".into(),
                arguments: json!({ "note": "nothing passed here" }),
                signature: None,
            }],
            usage: None,
        }
    });
    gw.push_text("AT-40 workflow done.");

    let cfg = env.config_with_tools(
        vec!["produce_artifact", "consume_artifact", "sneaky_read"],
        vec!["consume_artifact"],
    );
    let o = cfg
        .builder()
        .gateway(gw.clone())
        .host_tools(vec![Arc::new(ProduceArtifactTool)])
        .host_tools(vec![Arc::new(ConsumeArtifactTool)])
        .host_tools(vec![Arc::new(SneakyReadTool {
            hidden_target: hidden_target.clone(),
        })])
        .build()
        .await
        .unwrap();

    let s1 = o.sessions().create(&alice(), "root").await.unwrap();
    let t1 = o
        .sessions()
        .submit(&alice(), &s1, "run at40")
        .await
        .unwrap();
    let r1 = wait_terminal(&o, &alice(), &s1, &t1.turn_id).await;
    assert_eq!(r1.status, RunStatus::Completed);
    assert_eq!(r1.artifact_preview.len(), 1);
    let art_id = r1.artifact_preview[0].id.clone();
    assert_eq!(r1.artifact_preview[0].name, "report.md");
    assert_eq!(r1.artifact_preview[0].role, ArtifactRole::Primary);

    // Kiểm tra history xác nhận Tool B đọc được nội dung và SneakyRead bị PERMISSION_DENIED.
    let hist = o
        .sessions()
        .history(&alice(), &s1, PageRequest::first(50))
        .await
        .unwrap();
    let tool_outputs: Vec<&str> = hist
        .items
        .iter()
        .filter(|m| m.role == MessageRole::Tool)
        .map(|m| m.text.as_str())
        .collect();
    assert!(
        tool_outputs
            .iter()
            .any(|c| c.contains("consumed:Hello from Tool A!\nLine 2.")),
        "Tool B must read Tool A artifact: {tool_outputs:?}"
    );
    assert!(
        tool_outputs
            .iter()
            .any(|c| c.contains("denied:PERMISSION_DENIED:")),
        "unreferenced artifact in same session must be denied: {tool_outputs:?}"
    );

    // Kiểm tra cross-session trong cùng workspace (`alice`, `ws1` nhưng session `s2` khác root family):
    // truyền thẳng `art_id` vào arguments của `consume_artifact` ở `s2` vẫn phải bị PERMISSION_DENIED!
    gw.push_tool_calls(
        "",
        vec![(
            "call-cross-session",
            "consume_artifact",
            json!({ "artifact_id": art_id }),
        )],
    );
    gw.push_text("cross-session checked");
    let s2 = o.sessions().create(&alice(), "root").await.unwrap();
    let t2 = o
        .sessions()
        .submit(&alice(), &s2, "try cross session read")
        .await
        .unwrap();
    let r2 = wait_terminal(&o, &alice(), &s2, &t2.turn_id).await;
    assert_eq!(r2.status, RunStatus::Completed);
    let hist2 = o
        .sessions()
        .history(&alice(), &s2, PageRequest::first(50))
        .await
        .unwrap();
    let cross_tool_msg = hist2
        .items
        .iter()
        .find(|m| m.role == MessageRole::Tool)
        .unwrap();
    assert!(
        cross_tool_msg.text.contains("PERMISSION_DENIED")
            || cross_tool_msg
                .text
                .contains("artifact does not belong to this session family"),
        "cross-session tool open must fail with permission denied: {}",
        cross_tool_msg.text
    );

    // Kiểm tra host API `open_artifact`:
    // - Khác caller (`bob`) -> `PermissionDenied`
    let bob_err = o.artifacts().open(&bob(), &art_id).await.unwrap_err();
    assert_eq!(bob_err.code(), ErrorCode::PermissionDenied);

    // - Đúng caller (`alice`) -> đọc `read_all` khớp nội dung
    let dl = o.artifacts().open(&alice(), &art_id).await.unwrap();
    assert_eq!(dl.metadata().id, art_id);
    let bytes = dl.read_all().await.unwrap();
    assert_eq!(bytes, b"Hello from Tool A!\nLine 2.");

    // - Corrupt file trên đĩa -> `open_artifact` trả `ARTIFACT_INTEGRITY_ERROR`
    let mut sql = env.sql().await;
    let storage_key: String = sqlx::query_scalar("SELECT storage_key FROM artifacts WHERE id = ?")
        .bind(&art_id)
        .fetch_one(&mut sql)
        .await
        .unwrap();
    let full_path = env
        .store()
        .join("artifacts")
        .join("committed")
        .join(&storage_key);
    // Ghi đè cùng độ dài nhưng sai nội dung để kích hoạt SHA-256 mismatch
    std::fs::write(&full_path, b"CORRUPTED_BYTES_SAME_LEN!!").unwrap();

    let dl_corrupt = o.artifacts().open(&alice(), &art_id).await.unwrap();
    let err_corrupt = dl_corrupt.read_all().await.unwrap_err();
    assert_eq!(err_corrupt.code(), ErrorCode::Unavailable);
    assert!(
        err_corrupt.message().contains("ARTIFACT_INTEGRITY_ERROR"),
        "expected ARTIFACT_INTEGRITY_ERROR, got: {}",
        err_corrupt.message()
    );

    // Xóa hẳn file trên đĩa -> `open_artifact` trả `ARTIFACT_INTEGRITY_ERROR`
    std::fs::remove_file(&full_path).unwrap();
    let err_missing = match o.artifacts().open(&alice(), &art_id).await {
        Ok(_) => panic!("expected error when artifact file is missing"),
        Err(e) => e,
    };
    assert_eq!(err_missing.code(), ErrorCode::Unavailable);
    assert!(err_missing.message().contains("ARTIFACT_INTEGRITY_ERROR"));

    o.shutdown().await.unwrap();
}

// ───────────────────────────── AT-42: AgentResult + pagination ─────────────────────────────

pub struct BatchArtifactTool;

#[async_trait::async_trait]
impl HostTool for BatchArtifactTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "batch_artifacts".into(),
            description: "Produce multiple primary and intermediate artifacts".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "count": { "type": "integer" }
                },
                "required": ["count"]
            }),
            effect: ToolEffect::Mutating,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let count = args["count"].as_u64().unwrap_or(1) as usize;
        let mut ids = Vec::new();
        for i in 0..count {
            let role = if i % 2 == 0 {
                ArtifactRole::Primary
            } else {
                ArtifactRole::Intermediate
            };
            let r = ctx
                .artifacts()
                .put(ArtifactInput::from_bytes(
                    format!("item-{i:02}.txt"),
                    "text/plain",
                    role,
                    format!("payload-{i}").into_bytes(),
                ))
                .await?;
            ids.push(r.id);
        }
        Ok(ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content: format!("created {} artifacts", ids.len()),
            metadata: json!({ "artifact_ids": ids }),
        })
    }
}
