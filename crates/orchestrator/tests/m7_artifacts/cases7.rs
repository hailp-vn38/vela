#![allow(unused_imports)]
use super::cases1::*;
use super::cases2::*;
use super::cases3::*;
use super::cases4::*;
use super::cases5::*;
use super::cases6::*;
use super::cases8::*;
use super::cases9::*;
use super::cases10::*;
use super::support::*;

#[tokio::test]
pub async fn workload_2_document_conversion_and_knowledge_ingest_without_fake_receipt() {
    let env = Env::new();
    let cfg = env.config_with_tools(vec!["doc_convert", "knowledge_ingest"], vec![]);

    let ingest_attempts = Arc::new(AtomicUsize::new(0));
    let receipts = Arc::new(Mutex::new(HashMap::new()));
    let gw = ScriptedGateway::new();

    // 1) Convert `architecture.pdf` -> `document.md` + `document-summary.md`
    gw.push_tool_calls(
        "",
        vec![(
            "call-conv",
            "doc_convert",
            json!({ "source_name": "architecture.pdf" }),
        )],
    );

    let doc_id_holder = Arc::new(Mutex::new(String::new()));
    let holder_1 = doc_id_holder.clone();
    // 2) Gọi `knowledge_ingest` lần 1 (nhận `pending`)
    gw.push_with(move |req: &ModelRequest| {
        let last_tool = req
            .messages
            .iter()
            .rev()
            .find(|m| m.role == ModelRole::Tool)
            .unwrap();
        let parsed: Value = serde_json::from_str(&last_tool.text).unwrap();
        let doc_id = parsed["document_artifact_id"].as_str().unwrap().to_string();
        *holder_1.lock().unwrap() = doc_id.clone();
        ModelResponse {
            text: String::new(),
            finish_reason: "tool_use".into(),
            tool_calls: vec![ModelToolCall {
                id: "call-kb-1".into(),
                name: "knowledge_ingest".into(),
                arguments: json!({
                    "document_artifact_id": doc_id,
                    "idempotency_key": "idem-arch-pdf-v1"
                }),
                signature: None,
            }],
            usage: None,
        }
    });
    // 3) Gọi `knowledge_ingest` lần 2 (nhận lỗi `KNOWLEDGE_UPSTREAM_TIMEOUT`)
    let holder_2 = doc_id_holder.clone();
    gw.push_with(move |_| {
        let doc_id = holder_2.lock().unwrap().clone();
        ModelResponse {
            text: String::new(),
            finish_reason: "tool_use".into(),
            tool_calls: vec![ModelToolCall {
                id: "call-kb-2".into(),
                name: "knowledge_ingest".into(),
                arguments: json!({
                    "document_artifact_id": doc_id,
                    "idempotency_key": "idem-arch-pdf-v1"
                }),
                signature: None,
            }],
            usage: None,
        }
    });
    // 4) Gọi `knowledge_ingest` lần 3 cùng `idempotency_key` -> `indexed` với `kb-doc-9001`
    let holder_3 = doc_id_holder.clone();
    gw.push_with(move |_| {
        let doc_id = holder_3.lock().unwrap().clone();
        ModelResponse {
            text: String::new(),
            finish_reason: "tool_use".into(),
            tool_calls: vec![ModelToolCall {
                id: "call-kb-3".into(),
                name: "knowledge_ingest".into(),
                arguments: json!({
                    "document_artifact_id": doc_id,
                    "idempotency_key": "idem-arch-pdf-v1"
                }),
                signature: None,
            }],
            usage: None,
        }
    });
    gw.push_text("Document converted and indexed as kb-doc-9001.");

    let o = cfg
        .builder()
        .gateway(gw)
        .host_tools(vec![Arc::new(DocConvertTool)])
        .host_tools(vec![Arc::new(KnowledgeIngestTool {
            attempts: ingest_attempts.clone(),
            receipts_by_key: receipts.clone(),
        })])
        .build()
        .await
        .unwrap();

    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let turn = o
        .sessions()
        .submit(&alice(), &sid, "convert and ingest architecture.pdf")
        .await
        .unwrap();
    let res = wait_terminal(&o, &alice(), &sid, &turn.turn_id).await;
    assert_eq!(res.status, RunStatus::Completed);
    assert_eq!(ingest_attempts.load(Ordering::SeqCst), 3);

    // Chỉ có đúng 2 local artifacts (`document.md` và `document-summary.md`), KHÔNG có fake
    // local artifact nào được tạo cho Knowledge Base receipt!
    assert_eq!(res.artifact_preview.len(), 2);
    let names: Vec<&str> = res
        .artifact_preview
        .iter()
        .map(|a| a.name.as_str())
        .collect();
    assert_eq!(names, vec!["document.md", "document-summary.md"]);

    o.shutdown().await.unwrap();
}

// ───────────────────────────── Workload Fixture 3: Media generation ─────────────────────────────

pub struct MediaGenerateTool {
    pub jobs_created: Arc<AtomicUsize>,
    pub crash_after_accept: Arc<AtomicBool>,
}

#[async_trait::async_trait]
impl HostTool for MediaGenerateTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "media_generate".into(),
            description: "Submit or poll an async media generation job and download artifact"
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "prompt": { "type": "string" },
                    "existing_job_state_artifact_id": { "type": "string" }
                },
                "required": ["prompt"]
            }),
            effect: ToolEffect::Mutating,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        // Nếu đã có job state artifact từ lần trước (truyền vào để reconcile sau crash),
        // đọc `provider_job_id` đã lưu thay vì tạo job mới trên upstream!
        if let Some(state_art_id) = args["existing_job_state_artifact_id"].as_str() {
            let mut reader = ctx.artifacts().open(state_art_id).await?;
            let buf = reader.read_all().await?;
            let state: Value = serde_json::from_slice(&buf).unwrap();
            let job_id = state["provider_job_id"].as_str().unwrap();

            // Tải kết quả từ job_id cũ qua streaming reader và publish thành Primary artifact
            let media_bytes = format!("PNG_BINARY_PAYLOAD_FOR_{job_id}").into_bytes();
            let media_art = ctx
                .artifacts()
                .put(ArtifactInput::from_reader(
                    "generated-banner.png",
                    "image/png",
                    ArtifactRole::Primary,
                    std::io::Cursor::new(media_bytes),
                ))
                .await?;
            return Ok(ToolOutcome {
                call_id: ctx.scope().tool_call_id.clone(),
                content: serde_json::to_string(&json!({
                    "job_status": "completed",
                    "provider_job_id": job_id,
                    "media_artifact_id": media_art.id,
                }))
                .unwrap(),
                metadata: json!({
                    "artifact_ids": [media_art.id],
                    "provider_job_id": job_id,
                }),
            });
        }

        // Lần đầu: đăng ký job với upstream, ghi durable job state manifest + CAS checkpoint
        let job_num = self.jobs_created.fetch_add(1, Ordering::SeqCst) + 1;
        let job_id = format!("media-job-{job_num:04}");
        let job_state = ctx
            .artifacts()
            .put(ArtifactInput::from_bytes(
                "media-job-state.json",
                "application/json",
                ArtifactRole::Intermediate,
                serde_json::to_vec(&json!({
                    "job_status": "accepted",
                    "provider_job_id": job_id,
                }))
                .unwrap(),
            ))
            .await?;
        ctx.checkpoint().commit(&job_state.id, None).await?;

        if self.crash_after_accept.load(Ordering::SeqCst) {
            // Mô phỏng crash/panic khi invocation Mutating đang in-flight nhưng đã kịp
            // persist `checkpoint_artifact_id` chứa `provider_job_id`! Executor bắt panic
            // và đánh dấu invocation/run là `interrupted` (`TOOL_OUTCOME_UNKNOWN`), chờ
            // operator reconcile mà không tự replay.
            panic!("simulated crash after persisting accepted media job checkpoint");
        }

        unreachable!("first call in test always crashes after accept")
    }
}
