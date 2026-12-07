#[path = "m5_process/harness.rs"]
mod harness;
use harness::*;
use orchestrator::test_support::ScriptedGateway;
use orchestrator::{ErrorCode, PageRequest, RunStatus, VerifiedToolResolution};
use sqlx::Row;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

// ─────────────────────────────── scenarios ───────────────────────────────

#[tokio::test]
async fn at12_at24_at34_at49_at50_sigkill_between_effect_and_result() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    prepare_dir(dir);
    let mut crashed = spawn_child(dir, "mutation").await;
    assert!(
        dir.join("effect.marker").exists(),
        "the side effect really happened"
    );

    // AT-50 bằng lock thật của process đang sống.
    let gw = ScriptedGateway::new();
    let runs = Arc::new(AtomicUsize::new(0));
    let denied = open(dir, &gw, &runs, false)
        .await
        .err()
        .expect("lock is held");
    assert_eq!(denied.code(), ErrorCode::StoreAlreadyOwned);

    crashed.crash();

    // Sau khi owner chết, build thành công và recovery chạy dưới owner guard mới.
    let o = open(dir, &gw, &runs, false)
        .await
        .expect("owner released by the OS");
    tokio::time::sleep(Duration::from_millis(300)).await;
    let r = o
        .sessions()
        .result(&alice(), &crashed.session, &crashed.turn)
        .await
        .unwrap();
    assert_eq!(r.status, RunStatus::Interrupted);
    assert_eq!(r.attempt, 0, "no new attempt while the outcome is unknown");
    assert_eq!(r.error.as_ref().unwrap().code, "TOOL_OUTCOME_UNKNOWN");
    assert_eq!(gw.call_count(), 0, "no LLM request with a dangling call");
    assert_eq!(
        runs.load(Ordering::SeqCst),
        0,
        "the mutation was not replayed"
    );
    assert!(tool_texts(&o, &crashed.session).await.is_empty());

    // AT-34: invocation chưa resolve hiển thị trung thực; input mới bị chặn.
    let mut c = sql(dir).await;
    let row = sqlx::query("SELECT id, status FROM tool_invocations WHERE tool_name = 'charge'")
        .fetch_one(&mut c)
        .await
        .unwrap();
    let (inv, status): (String, String) = (row.get(0), row.get(1));
    assert_eq!(status, "interrupted");
    let err = o
        .sessions()
        .submit(&alice(), &crashed.session, "carry on")
        .await
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::RecoveryBlocked);

    // AT-49: operator reconcile (bằng chứng ngoài hệ thống) rồi mới resume; không replay.
    gw.push_text("understood");
    o.resolve_interrupted_invocation(
        &operator(),
        &crashed.session,
        &inv,
        VerifiedToolResolution::ConfirmedNoEffect {
            evidence: "ledger shows no charge although the marker file exists".into(),
        },
    )
    .await
    .unwrap();
    let r = wait_terminal(&o, &crashed.session, &crashed.turn).await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(r.attempt, 1);
    assert_eq!(runs.load(Ordering::SeqCst), 0);
    assert!(tool_texts(&o, &crashed.session).await[0].contains("TOOL_NO_EFFECT_CONFIRMED"));
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn at17_at23_sigkill_at_a_safe_point_resumes_the_same_turn() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    prepare_dir(dir);
    let mut crashed = spawn_child(dir, "safe_point").await;
    crashed.crash();

    let gw = ScriptedGateway::new();
    gw.push_text("resumed after SIGKILL");
    let runs = Arc::new(AtomicUsize::new(0));
    let o = open(dir, &gw, &runs, false).await.unwrap();
    let r = wait_terminal(&o, &crashed.session, &crashed.turn).await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(r.turn_id, crashed.turn, "turn_id survives the crash");
    assert_eq!(r.attempt, 1);
    assert_eq!(r.output.as_deref(), Some("resumed after SIGKILL"));
    assert_eq!(gw.call_count(), 1);
    let history = o
        .sessions()
        .history(&alice(), &crashed.session, PageRequest::first(100))
        .await
        .unwrap()
        .items;
    assert_eq!(
        history.len(),
        2,
        "user input + one final answer, no duplicates"
    );
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn sigkill_while_a_child_is_active_recovers_parent_and_child_with_same_lineage() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    prepare_dir(dir);
    let mut crashed = spawn_child(dir, "child").await;
    let (child_session, child_turn): (String, String) = {
        let mut c = sql(dir).await;
        let row = sqlx::query(
            "SELECT child_session_id, child_turn_id FROM tool_invocations \
             WHERE tool_name = 'subagent'",
        )
        .fetch_one(&mut c)
        .await
        .unwrap();
        (row.get(0), row.get(1))
    };
    crashed.crash();

    // child chạy trước (parent chỉ chờ nó), rồi parent nhận kết quả của child.
    let gw = ScriptedGateway::new();
    gw.push_text("child answer after recovery");
    gw.push_text("parent summary");
    let runs = Arc::new(AtomicUsize::new(0));
    let o = open(dir, &gw, &runs, false).await.unwrap();
    let r = wait_terminal(&o, &crashed.session, &crashed.turn).await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(r.attempt, 1);
    assert_eq!(
        gw.call_count(),
        2,
        "one request per recovered run, no duplicate child"
    );

    let mut c = sql(dir).await;
    let link = sqlx::query(
        "SELECT child_session_id, child_turn_id FROM tool_invocations WHERE tool_name = 'subagent'",
    )
    .fetch_all(&mut c)
    .await
    .unwrap();
    assert_eq!(link.len(), 1, "same invocation, no second child admission");
    assert_eq!(link[0].get::<String, _>(0), child_session);
    assert_eq!(link[0].get::<String, _>(1), child_turn);
    let attempts = sqlx::query(
        "SELECT resume_attempt, status FROM agent_runs WHERE session_id = ?1 AND turn_id = ?2 \
         ORDER BY resume_attempt",
    )
    .bind(&child_session)
    .bind(&child_turn)
    .fetch_all(&mut c)
    .await
    .unwrap();
    let attempts: Vec<(i64, String)> = attempts.iter().map(|r| (r.get(0), r.get(1))).collect();
    assert_eq!(
        attempts,
        [(0, "interrupted".to_owned()), (1, "completed".to_owned())],
        "child recovery keeps child_turn_id"
    );
    let texts = tool_texts(&o, &crashed.session).await;
    assert!(
        texts[0].contains("child answer after recovery"),
        "{texts:?}"
    );
    o.shutdown().await.unwrap();
}
