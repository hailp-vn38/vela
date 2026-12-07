#![allow(unused_imports)]
use super::cases1::*;
use super::cases2::*;
use super::cases3::*;
use super::cases4::*;
use super::cases5::*;
use super::cases6::*;
use super::cases7::*;
use super::cases9::*;
use super::cases10::*;
use super::support::*;

#[tokio::test]
pub async fn workload_3_media_generation_persists_job_id_across_crash_and_reconciles() {
    let env = Env::new();
    let cfg = env.config_with_tools(vec!["media_generate"], vec![]);

    let jobs_created = Arc::new(AtomicUsize::new(0));
    let crash_after_accept = Arc::new(AtomicBool::new(true));
    let media_tool = Arc::new(MediaGenerateTool {
        jobs_created: jobs_created.clone(),
        crash_after_accept: crash_after_accept.clone(),
    });

    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "",
        vec![(
            "call-media-1",
            "media_generate",
            json!({ "prompt": "A futuristic rust crab banner" }),
        )],
    );

    let o = cfg
        .clone()
        .builder()
        .gateway(gw)
        .host_tools(vec![media_tool.clone()])
        .build()
        .await
        .unwrap();

    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let turn = o
        .sessions()
        .submit(&alice(), &sid, "generate banner")
        .await
        .unwrap();

    // Đợi tới khi `media_generate` đã tạo đúng 1 job trên upstream và commit `checkpoint_artifact_id`
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let (inv_id, ckpt_id) = loop {
        let mut sql = env.sql().await;
        let row = sqlx::query(
            "SELECT id, checkpoint_artifact_id FROM tool_invocations
             WHERE session_id = ? AND checkpoint_artifact_id IS NOT NULL",
        )
        .bind(&sid)
        .fetch_optional(&mut sql)
        .await
        .unwrap();
        if let Some(r) = row {
            let id: String = r.get("id");
            let ckpt: String = r.get("checkpoint_artifact_id");
            break (id, ckpt);
        }
        assert!(tokio::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(15)).await;
    };
    assert_eq!(jobs_created.load(Ordering::SeqCst), 1);

    // Khi `o.shutdown()` chạy trong lúc `media_generate` (Mutating) đang `running`, engine
    // sẽ ghi nhận invocation `inv_id` ở trạng thái `interrupted` và giữ nguyên `checkpoint_artifact_id`!
    o.shutdown().await.unwrap();

    // Khởi động Orchestrator 2 sau crash: vì `inv_id` là Mutating `interrupted`, startup recovery
    // đánh dấu run `Interrupted` (`RECOVERY_BLOCKED`) chờ operator xác minh.
    crash_after_accept.store(false, Ordering::SeqCst);
    let gw2 = ScriptedGateway::new();
    let ckpt_for_resume = ckpt_id.clone();
    gw2.push_tool_calls(
        "",
        vec![(
            "call-media-poll",
            "media_generate",
            json!({
                "prompt": "A futuristic rust crab banner",
                "existing_job_state_artifact_id": ckpt_for_resume,
            }),
        )],
    );
    gw2.push_text("Banner generated from existing job media-job-0001.");

    let o2 = cfg
        .builder()
        .gateway(gw2)
        .host_tools(vec![media_tool])
        .build()
        .await
        .unwrap();

    let interrupted_res = wait_terminal(&o2, &alice(), &sid, &turn.turn_id).await;
    assert_eq!(interrupted_res.status, RunStatus::Interrupted);

    // Operator kiểm tra `ckpt_id` đã lưu, resolve invocation bị gián đoạn, và để run tiếp tục
    let op = OperatorContext::new("op-media", "alice", "ws1").with_resolve_capability();
    o2.resolve_interrupted_invocation(
        &op,
        &sid,
        &inv_id,
        VerifiedToolResolution::ConfirmedCompleted {
            outcome: ToolOutcome {
                call_id: "call-media-1".into(),
                content: format!("job accepted before crash, state in {ckpt_id}"),
                metadata: json!({
                    "artifact_ids": [ckpt_id],
                    "provider_job_id": "media-job-0001"
                }),
            },
            evidence: "verified upstream job media-job-0001 exists".into(),
        },
    )
    .await
    .unwrap();

    let final_res = wait_terminal(&o2, &alice(), &sid, &turn.turn_id).await;
    assert_eq!(final_res.status, RunStatus::Completed);
    assert_eq!(
        jobs_created.load(Ordering::SeqCst),
        1,
        "must not submit a duplicate media generation job after restart"
    );

    // Kiểm tra artifact `generated-banner.png` đã được publish và verify SHA-256
    let banner = final_res
        .artifact_preview
        .iter()
        .find(|a| a.name == "generated-banner.png")
        .expect("generated-banner.png must be in artifact_preview");
    assert_eq!(banner.role, ArtifactRole::Primary);
    let dl = o2.artifacts().open(&alice(), &banner.id).await.unwrap();
    assert_eq!(
        dl.read_all().await.unwrap(),
        b"PNG_BINARY_PAYLOAD_FOR_media-job-0001"
    );

    o2.shutdown().await.unwrap();
}

// ───────────────────────────── Long-running >100 steps + compaction + disconnect + restart ─────────────────────────────

pub struct StepArtifactTool;

#[async_trait::async_trait]
impl HostTool for StepArtifactTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "step_artifact".into(),
            description: "Write a step artifact and emit progress".into(),
            input_schema: json!({
                "type": "object",
                "properties": { "step": { "type": "integer" } },
                "required": ["step"]
            }),
            effect: ToolEffect::ReadOnly,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let step = args["step"].as_u64().unwrap_or(0);
        ctx.progress(&format!("executing step {step}"));
        let role = if step.is_multiple_of(10) {
            ArtifactRole::Primary
        } else {
            ArtifactRole::Intermediate
        };
        let art = ctx
            .artifacts()
            .put(ArtifactInput::from_bytes(
                format!("step-{step:03}.txt"),
                "text/plain",
                role,
                format!("step-{step:03}-content-{}", "x".repeat(120)).into_bytes(),
            ))
            .await?;
        if step.is_multiple_of(5) {
            let prev = ctx.checkpoint().current().await?;
            ctx.checkpoint().commit(&art.id, prev.as_deref()).await?;
        }
        Ok(ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content: format!("step {step} produced {} ({})", art.id, "y".repeat(120)),
            metadata: json!({ "artifact_ids": [art.id] }),
        })
    }
}
