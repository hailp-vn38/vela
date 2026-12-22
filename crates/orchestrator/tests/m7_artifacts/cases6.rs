#![allow(unused_imports)]
use super::cases1::*;
use super::cases2::*;
use super::cases3::*;
use super::cases4::*;
use super::cases5::*;
use super::cases7::*;
use super::cases8::*;
use super::cases9::*;
use super::cases10::*;
use super::support::*;

#[tokio::test]
pub async fn workload_1_playlist_20_items_partial_failure_and_checkpoint_resume() {
    let env = Env::new();
    let cfg = env.config_with_tools(vec!["subagent"], vec!["process_playlist"]);

    let stop_after = Arc::new(Mutex::new(Some(10usize)));
    let asr_executions = Arc::new(Mutex::new(HashMap::new()));
    let playlist_tool = Arc::new(PlaylistBatchTool {
        stop_after_item: stop_after.clone(),
        asr_executions: asr_executions.clone(),
    });

    let gw = ScriptedGateway::new();
    // 1) Root uỷ quyền cho child `worker` chạy playlist 20 video
    gw.push_tool_calls(
        "",
        vec![(
            "call-sub-1",
            "subagent",
            json!({
                "agent": "worker",
                "description": "process 20-video playlist",
                "prompt": "Process the 20-video playlist and report per-item outcomes."
            }),
        )],
    );
    // 2) Child lần 1 gọi `process_playlist` nhưng bị gián đoạn ở item 10 (sau khi đã commit
    //    manifest chứa item 1..=10, trong đó item 7 lỗi ASR).
    gw.push_tool_calls(
        "",
        vec![(
            "call-pl-1",
            "process_playlist",
            json!({ "total_items": 20 }),
        )],
    );
    // 3) Child nhận lỗi gián đoạn kèm checkpoint ID, gỡ `stop_after` và gọi lại `process_playlist`
    //    với `resume_manifest_id` để chạy nốt item 11..=20 mà không chạy lại các item đã hoàn thành!
    let stop_after_clone = stop_after.clone();
    gw.push_with(move |req: &ModelRequest| {
        *stop_after_clone.lock().unwrap() = None;
        let last_tool = req
            .messages
            .iter()
            .rev()
            .find(|m| m.role == ModelRole::Tool)
            .unwrap();
        let ckpt = last_tool
            .text
            .split("checkpoint=")
            .nth(1)
            .unwrap()
            .trim()
            .trim_end_matches('"')
            .trim_end_matches('}')
            .to_string();
        ModelResponse {
            text: String::new(),
            finish_reason: "tool_use".into(),
            tool_calls: vec![ModelToolCall {
                id: "call-pl-2".into(),
                name: "process_playlist".into(),
                arguments: json!({
                    "total_items": 20,
                    "resume_manifest_id": ckpt
                }),
                signature: None,
            }],
            usage: None,
        }
    });
    // 4) Child hoàn tất và báo cáo kết quả cho Root
    gw.push_with(|req: &ModelRequest| {
        let last_tool = req
            .messages
            .iter()
            .rev()
            .find(|m| m.role == ModelRole::Tool)
            .unwrap();
        ModelResponse {
            text: format!("Worker playlist summary: {}", last_tool.text),
            finish_reason: "end_turn".into(),
            tool_calls: Vec::new(),
            usage: None,
        }
    });
    // 5) Root tổng hợp cho user: 18/20 thành công, 2 video (#7, #15) lỗi ASR
    gw.push_text("Playlist processed: 18/20 succeeded, 2 failed (items 7 and 15 due to ASR).");

    let o = cfg
        .builder()
        .gateway(gw)
        .host_tools(vec![playlist_tool])
        .build()
        .await
        .unwrap();

    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let turn = o
        .sessions()
        .submit(&alice(), &sid, "analyze 20 videos")
        .await
        .unwrap();
    let res = wait_terminal(&o, &alice(), &sid, &turn.turn_id).await;

    assert_eq!(res.status, RunStatus::Completed);
    assert!(
        res.output
            .as_deref()
            .unwrap()
            .contains("18/20 succeeded, 2 failed")
    );
    // `artifact_preview` của Root turn hiển thị các artifacts từ child turn (giới hạn mặc định 20)
    assert_eq!(res.artifact_preview.len(), 20);
    assert!(res.artifacts_next_cursor.is_some());

    // Kiểm chứng các item 1..=10 đã completed (trừ item 7 bị failed ở lần 1) chỉ chạy ASR đúng 1 lần!
    let execs = asr_executions.lock().unwrap().clone();
    for idx in 1..=20 {
        if idx == 7 {
            // Item 7 failed ở lần 1, không nằm trong `completed` nên khi resume được thử lại 1 lần nữa
            assert_eq!(execs.get(&idx).copied(), Some(2));
        } else {
            assert_eq!(
                execs.get(&idx).copied(),
                Some(1),
                "completed video #{idx} must not be re-transcribed on resume"
            );
        }
    }

    // Đọc manifest cuối cùng qua `list_artifacts` + `open_artifact` để chứng minh `RunStatus::Completed`
    // không che giấu 2 item lỗi (#7 và #15).
    let mut all_arts = Vec::new();
    let mut req_page = PageRequest::first(50);
    loop {
        let page = o
            .artifacts()
            .list(&alice(), &sid, &turn.turn_id, req_page)
            .await
            .unwrap();
        all_arts.extend(page.items);
        let Some(c) = page.next_cursor else {
            break;
        };
        req_page = PageRequest::after(c, 50);
    }
    let last_manifest = all_arts
        .iter()
        .rev()
        .find(|a| a.name == "playlist-manifest.json")
        .expect("playlist-manifest.json must be published");
    let dl = o
        .artifacts()
        .open(&alice(), &last_manifest.id)
        .await
        .unwrap();
    let manifest_val: Value = serde_json::from_slice(&dl.read_all().await.unwrap()).unwrap();
    assert_eq!(manifest_val["completed_count"], 18);
    assert_eq!(manifest_val["failed_count"], 2);

    o.shutdown().await.unwrap();
}

// ───────────────────────────── Workload Fixture 2: Document conversion + Knowledge ─────────────────────────────

pub struct DocConvertTool;

#[async_trait::async_trait]
impl HostTool for DocConvertTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "doc_convert".into(),
            description: "Convert PDF/DOCX into document.md and document-summary.md".into(),
            input_schema: json!({
                "type": "object",
                "properties": { "source_name": { "type": "string" } },
                "required": ["source_name"]
            }),
            effect: ToolEffect::Mutating,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let src = args["source_name"].as_str().unwrap_or("spec.pdf");
        let doc_md = ctx
            .artifacts()
            .put(ArtifactInput::from_bytes(
                "document.md",
                "text/markdown",
                ArtifactRole::Primary,
                format!("# Converted from {src}\n\nFull normalized markdown content.").into_bytes(),
            ))
            .await?;
        let summary_md = ctx
            .artifacts()
            .put(ArtifactInput::from_bytes(
                "document-summary.md",
                "text/markdown",
                ArtifactRole::Primary,
                format!("Summary of {src}: 1 section, verified.").into_bytes(),
            ))
            .await?;
        Ok(ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content: serde_json::to_string(&json!({
                "document_artifact_id": doc_md.id,
                "summary_artifact_id": summary_md.id,
            }))
            .unwrap(),
            metadata: json!({
                "artifact_ids": [doc_md.id, summary_md.id],
            }),
        })
    }
}

pub struct KnowledgeIngestTool {
    pub attempts: Arc<AtomicUsize>,
    pub receipts_by_key: Arc<Mutex<HashMap<String, String>>>,
}

#[async_trait::async_trait]
impl HostTool for KnowledgeIngestTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "knowledge_ingest".into(),
            description: "Ingest converted document artifact into external Knowledge Base".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "document_artifact_id": { "type": "string" },
                    "idempotency_key": { "type": "string" }
                },
                "required": ["document_artifact_id", "idempotency_key"]
            }),
            effect: ToolEffect::Mutating,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let doc_id = args["document_artifact_id"].as_str().unwrap();
        let idem_key = args["idempotency_key"].as_str().unwrap();

        // Đọc và verify `document.md` qua `ToolContext::artifacts().open`
        let mut reader = ctx.artifacts().open(doc_id).await?;
        let bytes = reader.read_all().await?;
        assert!(!bytes.is_empty());

        let n = self.attempts.fetch_add(1, Ordering::SeqCst) + 1;
        if n == 1 {
            // Lần 1: Knowledge service trả `pending` -> KHÔNG tạo local artifact giả làm KB receipt!
            return Ok(ToolOutcome {
                call_id: ctx.scope().tool_call_id.clone(),
                content: serde_json::to_string(&json!({
                    "ingest_status": "pending",
                    "idempotency_key": idem_key,
                    "knowledge_document_id": Value::Null,
                }))
                .unwrap(),
                metadata: json!({
                    "ingest_status": "pending",
                    "idempotency_key": idem_key,
                }),
            });
        }
        if n == 2 {
            // Lần 2: Knowledge service trả lỗi tạm thời -> KHÔNG tạo receipt giả
            return Err(tool_err(
                "KNOWLEDGE_UPSTREAM_TIMEOUT",
                "Knowledge service timed out before indexing",
            ));
        }

        // Lần 3: Reconcile theo cùng `idempotency_key` thành công, trả `knowledge_document_id` thật
        let kb_id = self
            .receipts_by_key
            .lock()
            .unwrap()
            .entry(idem_key.to_string())
            .or_insert_with(|| "kb-doc-9001".to_string())
            .clone();
        Ok(ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content: serde_json::to_string(&json!({
                "ingest_status": "indexed",
                "idempotency_key": idem_key,
                "knowledge_document_id": kb_id,
            }))
            .unwrap(),
            metadata: json!({
                "ingest_status": "indexed",
                "idempotency_key": idem_key,
                "knowledge_document_id": kb_id,
            }),
        })
    }
}
