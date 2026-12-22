#![allow(unused_imports)]
use super::cases1::*;
use super::cases2::*;
use super::cases3::*;
use super::cases5::*;
use super::cases6::*;
use super::cases7::*;
use super::cases8::*;
use super::cases9::*;
use super::cases10::*;
use super::support::*;

#[tokio::test]
pub async fn at47_fault_windows_cas_conflicts_and_startup_orphan_sweep() {
    let env = Env::new();
    let mut cfg = env.config_with_tools(vec!["checkpoint_fault_tool"], vec![]);
    cfg.runtime.artifact_staging_grace = Duration::from_millis(20);

    let fault = ArtifactFault::new();
    let mode = Arc::new(Mutex::new("fail_staging".to_string()));
    let gw = ScriptedGateway::new();

    // 1) Lỗi khi đang staging
    gw.push_tool_calls(
        "",
        vec![("c1", "checkpoint_fault_tool", json!({ "step": "1" }))],
    );
    // 2) Lỗi sau khi rename nhưng trước khi ghi SQLite metadata (tạo file orphan trong objects/)
    let mode_c2 = mode.clone();
    gw.push_with(move |_| {
        *mode_c2.lock().unwrap() = "fail_after_rename".into();
        ModelResponse {
            text: String::new(),
            finish_reason: "tool_use".into(),
            tool_calls: vec![ModelToolCall {
                id: "c2".into(),
                name: "checkpoint_fault_tool".into(),
                arguments: json!({ "step": "2" }),
                signature: None,
            }],
            usage: None,
        }
    });
    // 3) CAS thành công v1, lỗi trước CAS v2, conflict với stale pointer, rồi CAS thành công v2
    let mode_c3 = mode.clone();
    gw.push_with(move |_| {
        *mode_c3.lock().unwrap() = "cas_and_conflict".into();
        ModelResponse {
            text: String::new(),
            finish_reason: "tool_use".into(),
            tool_calls: vec![ModelToolCall {
                id: "c3".into(),
                name: "checkpoint_fault_tool".into(),
                arguments: json!({ "step": "3" }),
                signature: None,
            }],
            usage: None,
        }
    });
    gw.push_text("at47 complete");

    let o = cfg
        .clone()
        .builder()
        .gateway(gw.clone())
        .artifact_fault(fault.clone())
        .host_tools(vec![Arc::new(CheckpointFaultTool {
            fault: fault.clone(),
            mode: mode.clone(),
        })])
        .build()
        .await
        .unwrap();

    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let turn = o
        .sessions()
        .submit(&alice(), &sid, "run at47")
        .await
        .unwrap();
    let res = wait_terminal(&o, &alice(), &sid, &turn.turn_id).await;
    assert_eq!(res.status, RunStatus::Completed);
    assert_eq!(
        res.artifact_preview.len(),
        2,
        "only the 2 committed manifests exist in SQLite metadata"
    );

    // Tạo thêm một file mồ côi trong `artifacts/staging/dangling.part` để kiểm chứng startup sweep
    let staging_orphan = env
        .store()
        .join("artifacts")
        .join("staging")
        .join("dangling.part");
    std::fs::write(&staging_orphan, b"dangling staging bytes").unwrap();
    assert!(staging_orphan.exists());

    // Đợi quá `artifact_staging_grace` (20ms) rồi shutdown + build lại Orchestrator để kích hoạt
    // startup orphan sweep dưới owner lock.
    tokio::time::sleep(Duration::from_millis(50)).await;
    o.shutdown().await.unwrap();

    let o2 = cfg
        .builder()
        .gateway(gw)
        .host_tools(vec![Arc::new(CheckpointFaultTool { fault, mode })])
        .build()
        .await
        .unwrap();
    assert!(
        !staging_orphan.exists(),
        "startup orphan sweep must remove expired staging file"
    );

    // Mọi committed artifact (manifest v1 và v2) phải còn nguyên vẹn và đọc được
    for art in &res.artifact_preview {
        let dl = o2.artifacts().open(&alice(), &art.id).await.unwrap();
        let bytes = dl.read_all().await.unwrap();
        let val: Value = serde_json::from_slice(&bytes).unwrap();
        assert!(val["version"].as_u64().is_some());
    }
    o2.shutdown().await.unwrap();
}

// ───────────────────────────── Quotas, limits & interrupted invocation ─────────────────────────────

#[tokio::test]
pub async fn quotas_limits_and_interrupted_invocation_artifact_validation() {
    let env = Env::new();
    let mut cfg = env.config_with_tools(vec!["produce_artifact"], vec![]);
    cfg.runtime.artifact_max_bytes = 32;
    cfg.runtime.owner_workspace_quota_bytes = 48;
    cfg.runtime.download_max_bytes = 32;

    let fault = ArtifactFault::new();
    let gw = ScriptedGateway::new();

    // 1) Vượt `artifact_max_bytes` (32 bytes) -> `ARTIFACT_TOO_LARGE`
    gw.push_tool_calls(
        "",
        vec![(
            "call-too-large",
            "produce_artifact",
            json!({
                "name": "big.txt",
                "body": "0123456789abcdef0123456789abcdef_EXTRA"
            }),
        )],
    );
    // 2) Ghi 1 artifact 28 bytes (hợp lệ)
    gw.push_tool_calls(
        "",
        vec![(
            "call-ok-1",
            "produce_artifact",
            json!({
                "name": "ok1.txt",
                "body": "0123456789abcdef0123456789ab"
            }),
        )],
    );
    // 3) Ghi tiếp 1 artifact 28 bytes -> tổng 56 > `owner_workspace_quota_bytes` (48) -> `ARTIFACT_QUOTA_EXCEEDED`
    gw.push_tool_calls(
        "",
        vec![(
            "call-quota",
            "produce_artifact",
            json!({
                "name": "ok2.txt",
                "body": "0123456789abcdef0123456789ab"
            }),
        )],
    );
    gw.push_text("quota checks done");

    let o = cfg
        .clone()
        .builder()
        .gateway(gw.clone())
        .artifact_fault(fault.clone())
        .host_tools(vec![Arc::new(ProduceArtifactTool)])
        .build()
        .await
        .unwrap();

    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let turn = o
        .sessions()
        .submit(&alice(), &sid, "test limits")
        .await
        .unwrap();
    let res = wait_terminal(&o, &alice(), &sid, &turn.turn_id).await;
    assert_eq!(res.status, RunStatus::Completed);
    assert_eq!(res.artifact_preview.len(), 1);
    let committed_id = res.artifact_preview[0].id.clone();

    let hist = o
        .sessions()
        .history(&alice(), &sid, PageRequest::first(50))
        .await
        .unwrap();
    let tool_msgs: Vec<&str> = hist
        .items
        .iter()
        .filter(|m| m.role == MessageRole::Tool)
        .map(|m| m.text.as_str())
        .collect();
    assert!(
        tool_msgs.iter().any(|m| m.contains("ARTIFACT_TOO_LARGE")),
        "expected ARTIFACT_TOO_LARGE in {tool_msgs:?}"
    );
    assert!(
        tool_msgs
            .iter()
            .any(|m| m.contains("WORKSPACE_QUOTA_EXCEEDED")),
        "expected WORKSPACE_QUOTA_EXCEEDED in {tool_msgs:?}"
    );

    // 4) Kiểm tra `disk_reserve_bytes` qua simulated available disk bytes = 0
    fault.set_available_disk_bytes(Some(0));
    gw.push_tool_calls(
        "",
        vec![(
            "call-disk",
            "produce_artifact",
            json!({ "name": "tiny.txt", "body": "hi" }),
        )],
    );
    gw.push_text("disk reserve checked");
    let turn_disk = o
        .sessions()
        .submit(&alice(), &sid, "test disk")
        .await
        .unwrap();
    wait_terminal(&o, &alice(), &sid, &turn_disk.turn_id).await;
    fault.set_available_disk_bytes(None);

    let hist_disk = o
        .sessions()
        .history(&alice(), &sid, PageRequest::first(50))
        .await
        .unwrap();
    assert!(
        hist_disk
            .items
            .iter()
            .any(|m| m.role == MessageRole::Tool && m.text.contains("DISK_RESERVE_EXCEEDED")),
        "expected DISK_RESERVE_EXCEEDED when available disk < reserve"
    );

    // 5) Kiểm tra `resolve_interrupted_invocation` xác thực `metadata.artifact_ids`:
    // Giả lập một invocation `interrupted` trên session mới `sid_int`.
    let sid_int = o.sessions().create(&alice(), "root").await.unwrap();
    let fp = "scripted".to_string();
    o.shutdown().await.unwrap();

    let mut sql = env.sql().await;
    sqlx::query(
        "INSERT INTO messages(id, session_id, sequence, role, content_json)
         VALUES ('m-u', ?1, 1, 'user', '{\"text\":\"interrupt me\"}')",
    )
    .bind(&sid_int)
    .execute(&mut sql)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO agent_runs(
            id, session_id, agent_id, turn_id, resume_attempt,
            provider_id, model_id, provider_config_fingerprint, status, error_code
         ) VALUES (
            'r-int', ?1, 'root', 't-int', 0,
            'fake', 'model-x', ?2, 'interrupted', 'RECOVERY_BLOCKED'
         )",
    )
    .bind(&sid_int)
    .bind(&fp)
    .execute(&mut sql)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO messages(id, session_id, sequence, role, content_json, run_id)
         VALUES ('m-a', ?1, 2, 'assistant', '{\"text\":\"\",\"tool_calls\":[{\"id\":\"call-int\",\"name\":\"produce_artifact\",\"arguments\":{\"name\":\"x\",\"body\":\"y\"}}]}', 'r-int')",
    )
    .bind(&sid_int)
    .execute(&mut sql)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO tool_invocations(
            id, session_id, run_id, tool_call_id, assistant_message_id,
            tool_name, arguments_json, status
         ) VALUES (
            'inv-int', ?1, 'r-int', 'call-int', 'm-a',
            'produce_artifact', '{\"name\":\"x\",\"body\":\"y\"}', 'interrupted'
         )",
    )
    .bind(&sid_int)
    .execute(&mut sql)
    .await
    .unwrap();
    sqlx::query("UPDATE sessions SET next_sequence = 3 WHERE id = ?1")
        .bind(&sid_int)
        .execute(&mut sql)
        .await
        .unwrap();
    drop(sql);

    let gw2 = ScriptedGateway::new();
    gw2.push_text("resumed after verified resolution");
    let o2 = cfg
        .builder()
        .gateway(gw2)
        .host_tools(vec![Arc::new(ProduceArtifactTool)])
        .build()
        .await
        .unwrap();

    let op = OperatorContext::new("op-1", "alice", "ws1").with_resolve_capability();
    // 5a) Truyền `artifact_ids` không tồn tại -> phải bị từ chối với `InvalidInput`
    let bad_resolve = o2
        .resolve_interrupted_invocation(
            &op,
            &sid_int,
            "inv-int",
            VerifiedToolResolution::ConfirmedCompleted {
                outcome: ToolOutcome {
                    call_id: "call-int".into(),
                    content: "done".into(),
                    metadata: json!({ "artifact_ids": ["non-existent-art"] }),
                },
                evidence: "verify non-existent".into(),
            },
        )
        .await
        .unwrap_err();
    assert_eq!(bad_resolve.code(), ErrorCode::InvalidInput);

    // 5b) Truyền `committed_id` của session `sid` (cùng workspace nhưng khác session family) -> từ chối
    let cross_family_resolve = o2
        .resolve_interrupted_invocation(
            &op,
            &sid_int,
            "inv-int",
            VerifiedToolResolution::ConfirmedCompleted {
                outcome: ToolOutcome {
                    call_id: "call-int".into(),
                    content: "done".into(),
                    metadata: json!({ "artifact_ids": [committed_id] }),
                },
                evidence: "verify cross family".into(),
            },
        )
        .await
        .unwrap_err();
    assert_eq!(cross_family_resolve.code(), ErrorCode::InvalidInput);

    o2.shutdown().await.unwrap();
}

// ───────────────────────────── Consistent backup / restore ─────────────────────────────
