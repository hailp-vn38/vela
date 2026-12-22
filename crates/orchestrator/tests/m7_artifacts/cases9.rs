#![allow(unused_imports)]
use super::cases1::*;
use super::cases2::*;
use super::cases3::*;
use super::cases4::*;
use super::cases5::*;
use super::cases6::*;
use super::cases7::*;
use super::cases8::*;
use super::cases10::*;
use super::support::*;

#[tokio::test]
pub async fn long_running_over_100_steps_with_compaction_disconnect_and_restart() {
    let env = Env::new();
    let mut cfg = env.config_with_tools(vec!["step_artifact"], vec![]);
    // Đặt context_limit_tokens nhỏ để kích hoạt active-turn compaction nhiều lần trong >100 bước
    cfg.runtime.context_limit_tokens = 900;
    cfg.runtime.compaction_threshold_percent = 60;
    cfg.runtime.compaction_keep_recent = 4;
    cfg.runtime.artifact_preview_limit = 15;

    let gw = ScriptedGateway::new();
    // Cung cấp sẵn các bản tóm tắt cho compaction
    for _ in 1..=30 {
        gw.push_summary(Ok(
            "Compacted summary checkpoint: steps progressing cleanly.",
        ));
    }
    // Kịch bản 55 vòng gọi tool (`55 * 2 = 110` model/tool steps > 100 steps)
    for step in 1..=55 {
        let call_id = format!("call-step-{step}");
        gw.push_response_streamed(
            vec![StreamEvent::TextDelta(format!("thinking step {step}..."))],
            ModelResponse {
                text: String::new(),
                finish_reason: "tool_use".into(),
                tool_calls: vec![ModelToolCall {
                    id: call_id,
                    name: "step_artifact".into(),
                    arguments: json!({ "step": step }),
                    signature: None,
                }],
                usage: None,
            },
        );
    }
    gw.push_text("Completed 55 tool steps (>100 model/tool steps) with compaction.");

    let o = cfg
        .clone()
        .builder()
        .gateway(gw.clone())
        .host_tools(vec![Arc::new(StepArtifactTool)])
        .build()
        .await
        .unwrap();

    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let mut sub1 = o.subscribe(&alice(), &sid).await.unwrap();
    let turn = o
        .sessions()
        .submit(&alice(), &sid, "run >100 steps")
        .await
        .unwrap();

    // Đọc vài sự kiện từ `sub1` rồi chủ động drop `sub1` (mô phỏng client disconnect giữa chừng)
    let mut seen_events = 0;
    while seen_events < 6 {
        if let Some(FeedItem::Event(_)) = sub1.recv().await {
            seen_events += 1;
        }
    }
    drop(sub1);

    // Mở subscription mới + lấy snapshot trong khi turn vẫn đang chạy hoặc vừa xong
    let _sub2 = o.subscribe(&alice(), &sid).await.unwrap();
    let snap = o.snapshot(&alice(), &sid).await.unwrap();
    assert_eq!(snap.root.session_id, sid);

    let res = wait_terminal(&o, &alice(), &sid, &turn.turn_id).await;
    assert_eq!(res.status, RunStatus::Completed);
    assert_eq!(
        res.output.as_deref(),
        Some("Completed 55 tool steps (>100 model/tool steps) with compaction.")
    );
    assert_eq!(res.artifact_preview.len(), 15);
    assert!(res.artifacts_next_cursor.is_some());
    assert!(
        !gw.summary_requests().is_empty(),
        "active-turn compaction must have been triggered during >100 steps"
    );

    // Shutdown và restart sang Orchestrator mới để kiểm chứng canonical reconstruction sau restart
    o.shutdown().await.unwrap();
    let o2 = cfg
        .builder()
        .gateway(gw)
        .host_tools(vec![Arc::new(StepArtifactTool)])
        .build()
        .await
        .unwrap();

    let res_after = o2
        .sessions()
        .result(&alice(), &sid, &turn.turn_id)
        .await
        .unwrap();
    assert_eq!(res_after.status, RunStatus::Completed);
    assert_eq!(res_after.output, res.output);
    assert_eq!(res_after.artifact_preview, res.artifact_preview);

    // Đếm tổng số artifacts của turn qua `list_artifacts` -> đúng 55 artifacts
    let mut total_arts = Vec::new();
    let mut req_page = PageRequest::first(25);
    loop {
        let page = o2
            .artifacts()
            .list(&alice(), &sid, &turn.turn_id, req_page)
            .await
            .unwrap();
        total_arts.extend(page.items);
        let Some(c) = page.next_cursor else {
            break;
        };
        req_page = PageRequest::after(c, 25);
    }
    assert_eq!(total_arts.len(), 55);

    // Kiểm tra mở artifact đầu và cuối sau restart
    for target in [&total_arts[0], &total_arts[54]] {
        let dl = o2.artifacts().open(&alice(), &target.id).await.unwrap();
        let b = dl.read_all().await.unwrap();
        assert_eq!(b.len() as u64, target.size_bytes);
    }

    // Kiểm tra compaction checkpoint đã bảo toàn `<preserved_artifact_refs>` trong SQLite
    let mut sql = env.sql().await;
    let compaction_json: String = sqlx::query_scalar(
        "SELECT content_json FROM messages WHERE session_id = ?1 AND role = 'compaction' \
         ORDER BY sequence DESC LIMIT 1",
    )
    .bind(&sid)
    .fetch_one(&mut sql)
    .await
    .unwrap();
    assert!(
        compaction_json.contains("<preserved_artifact_refs>"),
        "compaction checkpoint must preserve structured artifact references: {compaction_json}"
    );
    assert!(
        compaction_json.contains(&total_arts[0].id),
        "compaction checkpoint must retain early artifact IDs even after truncation"
    );
    drop(sql);

    o2.shutdown().await.unwrap();
}

pub struct FakeArtifactMetadataTool;

#[async_trait::async_trait]
impl HostTool for FakeArtifactMetadataTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "fake_meta_tool".into(),
            description: "Return a fabricated artifact_id in metadata.artifact_ids".into(),
            input_schema: json!({
                "type": "object",
                "properties": { "fake_id": { "type": "string" } },
                "required": ["fake_id"]
            }),
            effect: ToolEffect::ReadOnly,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let fake_id = args["fake_id"].as_str().unwrap_or("art-fake");
        Ok(ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content: "claimed artifact".into(),
            metadata: json!({ "artifact_ids": [fake_id] }),
        })
    }
}

#[tokio::test]
pub async fn builtin_artifact_read_and_normal_tool_outcome_artifact_verification() {
    let env = Env::new();
    let cfg = env.config_with_tools(
        vec!["produce_artifact", "fake_meta_tool", "artifact_read"],
        vec![],
    );
    let gw = ScriptedGateway::new();

    // 1) Tạo 1 artifact hợp lệ
    gw.push_tool_calls(
        "",
        vec![(
            "call-p1",
            "produce_artifact",
            json!({
                "name": "guide.md",
                "body": "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ"
            }),
        )],
    );
    // 2) Đọc đoạn con bằng built-in `artifact_read` (`offset_bytes = 10, max_bytes = 8`)
    gw.push_with(|req: &ModelRequest| {
        let last_tool = req
            .messages
            .iter()
            .rev()
            .find(|m| m.role == ModelRole::Tool)
            .unwrap();
        let art_id = last_tool
            .text
            .strip_prefix("created artifact ")
            .unwrap()
            .trim()
            .to_string();
        ModelResponse {
            text: String::new(),
            finish_reason: "tool_use".into(),
            tool_calls: vec![ModelToolCall {
                id: "call-read-1".into(),
                name: "artifact_read".into(),
                arguments: json!({
                    "artifact_id": art_id,
                    "offset_bytes": 10,
                    "max_bytes": 8
                }),
                signature: None,
            }],
            usage: None,
        }
    });
    // 3) Gọi `fake_meta_tool` bịa ra `artifact_ids: ["art-does-not-exist"]` -> phải bị từ chối
    gw.push_tool_calls(
        "",
        vec![(
            "call-fake-meta",
            "fake_meta_tool",
            json!({ "fake_id": "art-does-not-exist" }),
        )],
    );
    gw.push_text("verified artifact_read and outcome metadata guard");

    let o = cfg
        .builder()
        .gateway(gw)
        .host_tools(vec![Arc::new(ProduceArtifactTool)])
        .host_tools(vec![Arc::new(FakeArtifactMetadataTool)])
        .build()
        .await
        .unwrap();

    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let turn = o
        .sessions()
        .submit(&alice(), &sid, "test built-in read")
        .await
        .unwrap();
    let res = wait_terminal(&o, &alice(), &sid, &turn.turn_id).await;
    assert_eq!(res.status, RunStatus::Completed);

    let hist = o
        .sessions()
        .history(&alice(), &sid, PageRequest::first(20))
        .await
        .unwrap();
    let tool_texts: Vec<&str> = hist
        .items
        .iter()
        .filter(|m| m.role == MessageRole::Tool)
        .map(|m| m.text.as_str())
        .collect();
    assert!(
        tool_texts.contains(&"ABCDEFGH"),
        "expected excerpt ABCDEFGH from built-in artifact_read in {tool_texts:?}"
    );
    assert!(
        tool_texts.iter().any(|t| t.contains("ARTIFACT_NOT_FOUND")),
        "expected ARTIFACT_NOT_FOUND when HostTool fabricates metadata.artifact_ids: {tool_texts:?}"
    );

    o.shutdown().await.unwrap();
}
