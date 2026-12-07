#![allow(unused_imports)]
use super::cases1::*;
use super::cases2::*;
use super::cases4::*;
use super::cases5::*;
use super::cases6::*;
use super::cases7::*;
use super::cases8::*;
use super::cases9::*;
use super::cases10::*;
use super::support::*;

#[tokio::test]
pub async fn at42_agent_result_preview_pagination_and_recovery_attempt_ownership() {
    let env = Env::new();
    let mut cfg = env.config_with_tools(vec!["batch_artifacts"], vec![]);
    cfg.runtime.artifact_preview_limit = 2;
    cfg.runtime.page_size = 2;

    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "",
        vec![("call-batch", "batch_artifacts", json!({ "count": 5 }))],
    );
    gw.push_text("attempt-1 finished with 5 artifacts");

    let o = cfg
        .clone()
        .builder()
        .gateway(gw.clone())
        .host_tools(vec![Arc::new(BatchArtifactTool)])
        .build()
        .await
        .unwrap();

    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let turn = o.sessions().submit(&alice(), &sid, "make 5").await.unwrap();
    let res = wait_terminal(&o, &alice(), &sid, &turn.turn_id).await;

    assert_eq!(res.status, RunStatus::Completed);
    assert_eq!(
        res.output.as_deref(),
        Some("attempt-1 finished with 5 artifacts")
    );
    assert_eq!(res.artifact_preview.len(), 2);
    assert!(res.artifacts_next_cursor.is_some());

    // Phân trang qua `list_artifacts` từ `artifacts_next_cursor` của `AgentResult`
    let mut all_refs = res.artifact_preview.clone();
    let mut cursor = res.artifacts_next_cursor.clone();
    while let Some(c) = cursor {
        let page = o
            .artifacts()
            .list(&alice(), &sid, &turn.turn_id, PageRequest::after(c, 2))
            .await
            .unwrap();
        all_refs.extend(page.items);
        cursor = page.next_cursor;
    }
    assert_eq!(all_refs.len(), 5);
    let names: Vec<&str> = all_refs.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "item-00.txt",
            "item-01.txt",
            "item-02.txt",
            "item-03.txt",
            "item-04.txt"
        ]
    );

    // Cursor gắn chặt với `(session_id, turn_id)`: dùng cho turn khác trên session khác phải trả `InvalidInput`
    let sid_other = o.sessions().create(&alice(), "root").await.unwrap();
    let turn_other = {
        gw.push_text("second session turn");
        let t2 = o
            .sessions()
            .submit(&alice(), &sid_other, "turn other")
            .await
            .unwrap();
        wait_terminal(&o, &alice(), &sid_other, &t2.turn_id).await;
        t2
    };
    let bad_cursor_err = o
        .artifacts()
        .list(
            &alice(),
            &sid_other,
            &turn_other.turn_id,
            PageRequest::after(res.artifacts_next_cursor.clone().unwrap(), 2),
        )
        .await
        .unwrap_err();
    assert_eq!(bad_cursor_err.code(), ErrorCode::InvalidInput);

    // Kiểm tra AT-42 khi có recovery attempt mới đang `Running`:
    // Giả lập attempt 0 trên `turn.turn_id` bị `interrupted` (dù đã từng có `final_message_id`)
    // để khi khởi động `o2`, startup recovery tạo attempt mới (`resume_attempt = 1`) đang `Running` ->
    // `result().output` phải là `None` khi attempt 1 đang chạy, nhưng `artifact_preview` vẫn có!
    o.shutdown().await.unwrap();
    let mut sql = env.sql().await;
    sqlx::query(
        "UPDATE agent_runs SET status = 'interrupted', error_code = 'INTERRUPTED' WHERE id = ?",
    )
    .bind(&res.run_id)
    .execute(&mut sql)
    .await
    .unwrap();
    drop(sql);

    let gw2 = ScriptedGateway::new();
    gw2.hold();
    gw2.push_text("attempt-2 canonical final answer");
    let o2 = cfg
        .builder()
        .gateway(gw2.clone())
        .host_tools(vec![Arc::new(BatchArtifactTool)])
        .build()
        .await
        .unwrap();

    // Khi attempt mới (`resume_attempt = 1`) đang giữ ở gateway (`Running`), `output` phải là `None`
    let running_res = o2
        .sessions()
        .result(&alice(), &sid, &turn.turn_id)
        .await
        .unwrap();
    assert_eq!(running_res.attempt, 1);
    assert_eq!(running_res.status, RunStatus::Running);
    assert_eq!(
        running_res.output, None,
        "running recovery attempt must not leak stale attempt-0 output"
    );
    assert_eq!(running_res.artifact_preview.len(), 2);

    gw2.release();
    let final_res = wait_terminal(&o2, &alice(), &sid, &turn.turn_id).await;
    assert_eq!(final_res.attempt, 1);
    assert_eq!(final_res.status, RunStatus::Completed);
    assert_eq!(
        final_res.output.as_deref(),
        Some("attempt-2 canonical final answer")
    );
    assert_eq!(final_res.artifact_preview.len(), 2);
    o2.shutdown().await.unwrap();
}

// ───────────────────────────── AT-47: Fault injection, CAS & orphan sweep ─────────────────────────────

pub struct CheckpointFaultTool {
    pub fault: Arc<ArtifactFault>,
    pub mode: Arc<Mutex<String>>,
}

#[async_trait::async_trait]
impl HostTool for CheckpointFaultTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "checkpoint_fault_tool".into(),
            description: "Test staging/rename/checkpoint CAS faults".into(),
            input_schema: json!({
                "type": "object",
                "properties": { "step": { "type": "string" } },
                "required": ["step"]
            }),
            effect: ToolEffect::Mutating,
        }
    }

    async fn execute(&self, ctx: ToolContext, _args: Value) -> Result<ToolOutcome, ToolError> {
        let mode = self.mode.lock().unwrap().clone();
        match mode.as_str() {
            "fail_staging" => {
                self.fault.set_fail_during_staging(true);
                let res = ctx
                    .artifacts()
                    .put(ArtifactInput::from_bytes(
                        "stage-fail.bin",
                        "application/octet-stream",
                        ArtifactRole::Intermediate,
                        vec![1, 2, 3, 4],
                    ))
                    .await;
                self.fault.set_fail_during_staging(false);
                let err = res.expect_err("staging fault must fail put");
                Ok(ToolOutcome {
                    call_id: ctx.scope().tool_call_id.clone(),
                    content: format!("staging_failed:{}", err.message),
                    metadata: Value::Null,
                })
            }
            "fail_after_rename" => {
                self.fault.set_fail_after_rename_before_metadata(true);
                let res = ctx
                    .artifacts()
                    .put(ArtifactInput::from_bytes(
                        "orphan-after-rename.bin",
                        "application/octet-stream",
                        ArtifactRole::Intermediate,
                        vec![9, 9, 9],
                    ))
                    .await;
                self.fault.set_fail_after_rename_before_metadata(false);
                let err = res.expect_err("post-rename fault must fail put");
                Ok(ToolOutcome {
                    call_id: ctx.scope().tool_call_id.clone(),
                    content: format!("rename_failed:{}", err.message),
                    metadata: Value::Null,
                })
            }
            "cas_and_conflict" => {
                assert_eq!(ctx.checkpoint().current().await?, None);
                let m1 = ctx
                    .artifacts()
                    .put(ArtifactInput::from_bytes(
                        "manifest-v1.json",
                        "application/json",
                        ArtifactRole::Intermediate,
                        serde_json::to_vec(&json!({ "version": 1, "completed": [1] })).unwrap(),
                    ))
                    .await?;
                ctx.checkpoint().commit(&m1.id, None).await?;
                assert_eq!(
                    ctx.checkpoint().current().await?.as_deref(),
                    Some(m1.id.as_str())
                );

                // Publish manifest v2 nhưng bật fault CAS -> pointer phải giữ nguyên ở m1
                let m2 = ctx
                    .artifacts()
                    .put(ArtifactInput::from_bytes(
                        "manifest-v2.json",
                        "application/json",
                        ArtifactRole::Intermediate,
                        serde_json::to_vec(&json!({ "version": 2, "completed": [1, 2] })).unwrap(),
                    ))
                    .await?;
                self.fault.set_fail_checkpoint_cas(true);
                let cas_err = ctx
                    .checkpoint()
                    .commit(&m2.id, Some(&m1.id))
                    .await
                    .expect_err("faulted CAS must fail");
                self.fault.set_fail_checkpoint_cas(false);
                assert_eq!(cas_err.code, "ARTIFACT_STORE_UNAVAILABLE");
                assert_eq!(
                    ctx.checkpoint().current().await?.as_deref(),
                    Some(m1.id.as_str()),
                    "failed CAS must leave pointer at m1"
                );

                // Stale expected_previous_id (`None` khi pointer đang là `m1`) -> `CHECKPOINT_CONFLICT`
                let conflict_err = ctx
                    .checkpoint()
                    .commit(&m2.id, None)
                    .await
                    .expect_err("stale expected_previous_id must conflict");
                assert_eq!(conflict_err.code, "CHECKPOINT_CONFLICT");

                // Commit đúng `expected_previous_id = Some(&m1.id)` -> thành công
                ctx.checkpoint().commit(&m2.id, Some(&m1.id)).await?;
                assert_eq!(
                    ctx.checkpoint().current().await?.as_deref(),
                    Some(m2.id.as_str())
                );

                Ok(ToolOutcome {
                    call_id: ctx.scope().tool_call_id.clone(),
                    content: format!("committed_v2:{}", m2.id),
                    metadata: json!({
                        "artifact_ids": [m1.id, m2.id],
                        "checkpoint_artifact_id": m2.id,
                    }),
                })
            }
            _ => unreachable!(),
        }
    }
}
