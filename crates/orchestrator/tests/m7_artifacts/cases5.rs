#![allow(unused_imports)]
use super::cases1::*;
use super::cases2::*;
use super::cases3::*;
use super::cases4::*;
use super::cases6::*;
use super::cases7::*;
use super::cases8::*;
use super::cases9::*;
use super::cases10::*;
use super::support::*;

#[tokio::test]
pub async fn consistent_backup_and_restore_preserves_sqlite_and_artifacts() {
    let env = Env::new();
    let cfg = env.config_with_tools(vec!["produce_artifact"], vec![]);
    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "",
        vec![(
            "call-b1",
            "produce_artifact",
            json!({
                "name": "backup-doc.md",
                "body": "# Canonical Backup Document\nVerified across restore."
            }),
        )],
    );
    gw.push_text("backup turn finished");

    let o = cfg
        .clone()
        .builder()
        .gateway(gw.clone())
        .host_tools(vec![Arc::new(ProduceArtifactTool)])
        .build()
        .await
        .unwrap();

    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let turn = o
        .sessions()
        .submit(&alice(), &sid, "create doc")
        .await
        .unwrap();
    let orig_res = wait_terminal(&o, &alice(), &sid, &turn.turn_id).await;
    assert_eq!(orig_res.status, RunStatus::Completed);
    assert_eq!(orig_res.artifact_preview.len(), 1);
    let art_ref = &orig_res.artifact_preview[0];

    // Tạo một staging file rác trước khi backup để chứng minh `backup_to` không copy file staging rác
    let staging_junk = env
        .store()
        .join("artifacts")
        .join("staging")
        .join("junk.part");
    std::fs::write(&staging_junk, b"uncommitted").unwrap();

    // Thực hiện `backup_to` ngay khi Orchestrator (và SQLite WAL) đang mở
    let backup_dir = env.dir.path().join("backup_snapshot");
    o.artifacts().backup_to(&backup_dir).await.unwrap();
    assert!(backup_dir.join("orchestrator.db").exists());
    assert!(
        !backup_dir
            .join("artifacts")
            .join("staging")
            .join("junk.part")
            .exists(),
        "backup_to must not copy uncommitted staging files"
    );

    o.shutdown().await.unwrap();

    // Khởi tạo một Orchestrator hoàn toàn mới trỏ trực tiếp vào `backup_dir`
    let mut restored_cfg = cfg;
    restored_cfg.store_dir = backup_dir;
    let o_restored = restored_cfg
        .builder()
        .gateway(gw)
        .host_tools(vec![Arc::new(ProduceArtifactTool)])
        .build()
        .await
        .unwrap();

    let restored_res = o_restored
        .sessions()
        .result(&alice(), &sid, &turn.turn_id)
        .await
        .unwrap();
    assert_eq!(restored_res.status, RunStatus::Completed);
    assert_eq!(restored_res.output, orig_res.output);
    assert_eq!(restored_res.artifact_preview, orig_res.artifact_preview);

    let dl = o_restored
        .artifacts()
        .open(&alice(), &art_ref.id)
        .await
        .unwrap();
    let bytes = dl.read_all().await.unwrap();
    assert_eq!(
        bytes,
        b"# Canonical Backup Document\nVerified across restore."
    );
    o_restored.shutdown().await.unwrap();
}

// ───────────────────────────── Workload Fixture 1: Playlist 20 items ─────────────────────────────

pub struct PlaylistBatchTool {
    /// Nếu `Some(k)`, dừng sớm sau khi commit item `k` (giả lập gián đoạn giữa chừng).
    pub stop_after_item: Arc<Mutex<Option<usize>>>,
    /// Đếm số lần thực sự chạy ASR cho từng item `1..=20` để chứng minh không chạy lại item đã xong.
    pub asr_executions: Arc<Mutex<HashMap<usize, usize>>>,
}

#[async_trait::async_trait]
impl HostTool for PlaylistBatchTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "process_playlist".into(),
            description: "Process a 20-video playlist with per-item artifacts and CAS manifest"
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "total_items": { "type": "integer" },
                    "resume_manifest_id": { "type": "string" }
                },
                "required": ["total_items"]
            }),
            effect: ToolEffect::Mutating,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let total = args["total_items"].as_u64().unwrap_or(20) as usize;
        let stop_at = *self.stop_after_item.lock().unwrap();

        // Nếu được truyền `resume_manifest_id`, đọc manifest từ `ArtifactStore`, verify từng
        // completed item artifact, rồi CAS-adopt manifest đó làm baseline cho invocation mới
        // (docs/17 §17.7: `expected_previous_id = None` vì invocation mới bắt đầu với `current() == None`).
        let mut completed: HashMap<usize, Value> = HashMap::new();
        let mut failed: HashMap<usize, String> = HashMap::new();
        let mut prev_manifest_id: Option<String> = ctx.checkpoint().current().await?;

        if let Some(resume_id) = args["resume_manifest_id"].as_str() {
            let mut reader = ctx.artifacts().open(resume_id).await?;
            let buf = reader.read_all().await?;
            let manifest: Value = serde_json::from_slice(&buf).unwrap();

            // CAS-commit `resume_id` làm checkpoint hiện tại của invocation trước để mở quyền
            // đọc các per-item artifacts được tham chiếu bên trong manifest đó!
            ctx.checkpoint()
                .commit(resume_id, prev_manifest_id.as_deref())
                .await?;
            prev_manifest_id = Some(resume_id.to_string());

            if let Some(items) = manifest["items"].as_array() {
                for item in items {
                    let idx = item["index"].as_u64().unwrap() as usize;
                    let status = item["status"].as_str().unwrap_or("");
                    if status == "completed" {
                        let t_id = item["transcript_artifact_id"].as_str().unwrap();
                        let a_id = item["analysis_artifact_id"].as_str().unwrap();
                        // Verify cả hai artifact của item đã hoàn thành đều mở và khớp SHA-256
                        let mut r1 = ctx.artifacts().open(t_id).await?;
                        let _ = r1.read_all().await?;
                        let mut r2 = ctx.artifacts().open(a_id).await?;
                        let _ = r2.read_all().await?;
                        completed.insert(idx, item.clone());
                    }
                }
            }
        }

        let mut all_artifact_ids = Vec::new();
        for idx in 1..=total {
            if completed.contains_key(&idx) {
                continue;
            }
            ctx.progress_with_percent(
                &format!("processing video {idx}/{total}"),
                ((idx * 100) / total) as u8,
            );
            *self.asr_executions.lock().unwrap().entry(idx).or_insert(0) += 1;

            // Hai video #7 và #15 bị lỗi ASR xác định
            if idx == 7 || idx == 15 {
                failed.insert(idx, format!("ASR_CORRUPT_AUDIO_TRACK at item {idx}"));
            } else {
                let transcript = ctx
                    .artifacts()
                    .put(ArtifactInput::from_bytes(
                        format!("video-{idx:02}-transcript.txt"),
                        "text/plain",
                        ArtifactRole::Intermediate,
                        format!("Transcript of video #{idx}: rust orchestrator m7.").into_bytes(),
                    ))
                    .await?;
                let analysis = ctx
                    .artifacts()
                    .put(ArtifactInput::from_bytes(
                        format!("video-{idx:02}-analysis.md"),
                        "text/markdown",
                        ArtifactRole::Primary,
                        format!(
                            "# Analysis #{idx}\nKey takeaway from transcript `{}`.",
                            transcript.id
                        )
                        .into_bytes(),
                    ))
                    .await?;
                all_artifact_ids.push(transcript.id.clone());
                all_artifact_ids.push(analysis.id.clone());
                completed.insert(
                    idx,
                    json!({
                        "index": idx,
                        "status": "completed",
                        "transcript_artifact_id": transcript.id,
                        "analysis_artifact_id": analysis.id,
                    }),
                );
            }

            // Ghi versioned `playlist-manifest.json` và nâng pointer qua CAS
            let mut items_vec = Vec::new();
            for i in 1..=total {
                if let Some(c) = completed.get(&i) {
                    items_vec.push(c.clone());
                } else if let Some(err) = failed.get(&i) {
                    items_vec.push(json!({
                        "index": i,
                        "status": "failed",
                        "error": err,
                    }));
                } else {
                    items_vec.push(json!({
                        "index": i,
                        "status": "pending",
                    }));
                }
            }
            let manifest_json = json!({
                "total_items": total,
                "completed_count": completed.len(),
                "failed_count": failed.len(),
                "items": items_vec,
            });
            let manifest_art = ctx
                .artifacts()
                .put(ArtifactInput::from_bytes(
                    "playlist-manifest.json",
                    "application/json",
                    ArtifactRole::Primary,
                    serde_json::to_vec_pretty(&manifest_json).unwrap(),
                ))
                .await?;
            ctx.checkpoint()
                .commit(&manifest_art.id, prev_manifest_id.as_deref())
                .await?;
            prev_manifest_id = Some(manifest_art.id.clone());
            all_artifact_ids.push(manifest_art.id);

            if stop_at == Some(idx) {
                return Err(tool_err(
                    "INTERRUPTED_BATCH",
                    format!(
                        "INTERRUPTED_AFTER_ITEM_{idx}: checkpoint={}",
                        prev_manifest_id.as_deref().unwrap_or("")
                    ),
                ));
            }
        }

        let final_manifest_id = prev_manifest_id.unwrap();
        Ok(ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content: serde_json::to_string(&json!({
                "manifest_artifact_id": final_manifest_id,
                "completed_count": completed.len(),
                "failed_count": failed.len(),
                "failed_items": [7, 15],
            }))
            .unwrap(),
            metadata: json!({
                "artifact_ids": all_artifact_ids,
                "checkpoint_artifact_id": final_manifest_id,
                "completed_count": completed.len(),
                "failed_count": failed.len(),
            }),
        })
    }
}
