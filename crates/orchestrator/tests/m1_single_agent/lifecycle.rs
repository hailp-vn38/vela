use super::support::*;
use orchestrator::test_support::ScriptedGateway;
use orchestrator::{ErrorCode, Orchestrator, RunStatus};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

#[tokio::test]
async fn at42_latest_attempt_owns_the_result_and_final_pointer() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_text("attempt-0 final");
    let o = env.build(&gw).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let t = o.sessions().submit(&alice(), &sid, "go").await.unwrap();
    let first = wait_terminal(&o, &sid, &t.turn_id).await;
    assert_eq!(first.output.as_deref(), Some("attempt-0 final"));

    // A newer attempt of the same turn (real recovery arrives in ticket 14) is already running.
    gw.hold();
    gw.push_text("attempt-1 final");
    let mut conn = env.sql().await;
    sqlx::query(
        "INSERT INTO agent_runs(id, session_id, agent_id, turn_id, resume_attempt, provider_id, \
         model_id, status) VALUES('run-attempt-1', ?1, 'root', ?2, 1, 'fake', 'model-x', 'running')",
    )
    .bind(&sid)
    .bind(&t.turn_id)
    .execute(&mut conn)
    .await
    .unwrap();
    wait_until(|| gw.call_count() == 2).await;

    let running = o
        .sessions()
        .result(&alice(), &sid, &t.turn_id)
        .await
        .unwrap();
    assert_eq!(running.run_id, "run-attempt-1");
    assert_eq!(running.attempt, 1);
    assert_eq!(running.status, RunStatus::Running);
    assert_eq!(running.output, None, "prior attempt's final must not leak");
    assert_eq!(running.final_message_id, None);

    gw.release();
    let last = wait_terminal(&o, &sid, &t.turn_id).await;
    assert_eq!(last.run_id, "run-attempt-1");
    assert_eq!(last.output.as_deref(), Some("attempt-1 final"));
    assert_ne!(last.final_message_id, first.final_message_id);
    let owner_run: String = sqlx::query_scalar("SELECT run_id FROM messages WHERE id = ?1")
        .bind(last.final_message_id.as_deref().unwrap())
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(owner_run, "run-attempt-1");
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn at46_every_model_request_carries_base_then_agent_prompt() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let o = env.build(&gw).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    for text in ["a", "b", "c"] {
        let t = o.sessions().submit(&alice(), &sid, text).await.unwrap();
        wait_terminal(&o, &sid, &t.turn_id).await;
    }
    let reqs = gw.requests();
    assert_eq!(reqs.len(), 3);
    for r in &reqs {
        assert!(
            r.system.starts_with(BASE.trim_end()),
            "base must come first"
        );
        assert!(r.system.ends_with(AGENT_PROMPT));
        assert_eq!(
            (r.provider_id.as_str(), r.model_id.as_str()),
            ("fake", "model-x")
        );
    }
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn at50_second_instance_fails_until_owner_releases_safely() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let first = env.build(&gw).await;
    let err = Orchestrator::builder(env.config())
        .gateway(gw.clone())
        .agents(Env::agents())
        .build()
        .await
        .err()
        .expect("second build must fail while owner is held");
    assert_eq!(err.code(), ErrorCode::StoreAlreadyOwned);
    assert_eq!(err.code().as_str(), "STORE_ALREADY_OWNED");

    // A held run: shutdown must join the worker before releasing the lock.
    let sid = first.sessions().create(&alice(), "root").await.unwrap();
    gw.hold();
    let turn = first
        .sessions()
        .submit(&alice(), &sid, "slow")
        .await
        .unwrap();
    wait_until(|| gw.call_count() == 1).await;
    first.shutdown().await.unwrap();
    first.shutdown().await.unwrap(); // idempotent
    let rejected = first
        .sessions()
        .submit(&alice(), &sid, "x")
        .await
        .unwrap_err();
    assert_eq!(rejected.code(), ErrorCode::ShuttingDown);

    // The interrupted turn (`SHUTTING_DOWN`) resumes safely on restart as a new attempt.
    gw.release();
    let second = env.build(&gw).await;
    let r = wait_terminal(&second, &sid, &turn.turn_id).await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(r.attempt, 1, "the same turn resumes as a new attempt");
    let next = second
        .sessions()
        .submit(&alice(), &sid, "next")
        .await
        .unwrap();
    let next = wait_terminal(&second, &sid, &next.turn_id).await;
    assert_eq!(next.status, RunStatus::Completed);
    second.shutdown().await.unwrap();
}

#[tokio::test]
async fn running_runs_left_by_a_dead_process_are_resumed_not_stuck() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let o = env.build(&gw).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    o.shutdown().await.unwrap();

    // A process that died while the run was still `running` (no shutdown).
    let mut conn = env.sql().await;
    sqlx::query(
        "INSERT INTO messages(id, session_id, sequence, role, content_json) \
         VALUES('m-stale', ?1, 1, 'user', '{\"text\":\"hello\"}')",
    )
    .bind(&sid)
    .execute(&mut conn)
    .await
    .unwrap();
    sqlx::query("UPDATE sessions SET next_sequence = 2 WHERE id = ?1")
        .bind(&sid)
        .execute(&mut conn)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO agent_runs(id, session_id, agent_id, turn_id, provider_id, model_id, \
         provider_config_fingerprint, status) \
         VALUES('stale', ?1, 'root', 'turn-stale', 'fake', 'model-x', 'scripted', 'running')",
    )
    .bind(&sid)
    .execute(&mut conn)
    .await
    .unwrap();

    // No unfinished tool and the routing identity is unchanged: a new attempt keeps the `turn_id`.
    let o2 = env.build(&gw).await;
    let r = wait_terminal(&o2, &sid, "turn-stale").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(r.attempt, 1);
    assert_eq!(r.output.as_deref(), Some("echo: hello"));
    assert_eq!(
        gw.call_count(),
        1,
        "one model request for the resumed attempt"
    );
    // The session is no longer blocked by the old claim.
    let t = o2.sessions().submit(&alice(), &sid, "ok").await.unwrap();
    wait_terminal(&o2, &sid, &t.turn_id).await;
    o2.shutdown().await.unwrap();
}

#[tokio::test]
async fn repeated_reconcile_never_spawns_a_duplicate_task() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.hold();
    let o = env.build(&gw).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let t = o.sessions().submit(&alice(), &sid, "slow").await.unwrap();
    wait_until(|| gw.call_count() == 1).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(gw.call_count(), 1, "owned run must not be spawned twice");
    gw.release();
    wait_terminal(&o, &sid, &t.turn_id).await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(gw.call_count(), 1, "terminal run must not be rescheduled");
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn crash_window_claim_without_spawn_is_rescheduled_in_live_process() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_text("rescued");
    let mut cfg = env.config();
    cfg.runtime.supervisor_sweep = Duration::from_secs(1);
    let o = env.build_with(cfg, Env::agents(), &gw).await;
    o.set_drop_admission_triggers(true);
    let sid = o.sessions().create(&alice(), "root").await.unwrap();

    // The claim is committed but the trigger is dropped: no task yet.
    let t = o.sessions().submit(&alice(), &sid, "hello").await.unwrap();
    let pending = o
        .sessions()
        .result(&alice(), &sid, &t.turn_id)
        .await
        .unwrap();
    assert_eq!(pending.status, RunStatus::Running);
    assert_eq!(gw.call_count(), 0);

    // The periodic sweep picks the stranded claim up and runs it exactly once.
    let r = wait_terminal(&o, &sid, &t.turn_id).await;
    assert_eq!(r.status, RunStatus::Completed);
    assert_eq!(r.output.as_deref(), Some("rescued"));
    assert_eq!(gw.call_count(), 1);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn build_creates_store_with_owner_lock_and_clean_install_schema() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let o = env.build(&gw).await;
    assert!(Path::new(&env.store().join("orchestrator.db")).exists());
    assert!(Path::new(&env.store().join("owner.lock")).exists());
    let mut conn = env.sql().await;
    let mode: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(mode, "wal");
    let idx: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='idx_one_active_run_per_session'",
    )
    .fetch_one(&mut conn)
    .await
    .unwrap();
    assert_eq!(idx, 1);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn concurrent_submit_yields_exactly_one_claim_across_sixteen_callers() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.hold();
    let o = Arc::new(env.build(&gw).await);
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let mut tasks = Vec::new();
    for i in 0..16 {
        let (o, sid) = (o.clone(), sid.clone());
        tasks.push(tokio::spawn(async move {
            o.sessions()
                .submit(&alice(), &sid, &format!("msg-{i}"))
                .await
        }));
    }
    let mut accepted = Vec::new();
    for t in tasks {
        match t.await.unwrap() {
            Ok(turn) => accepted.push(turn),
            Err(e) => assert_eq!(e.code(), ErrorCode::SessionBusy, "{e}"),
        }
    }
    assert_eq!(accepted.len(), 1);
    let mut conn = env.sql().await;
    let runs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM agent_runs WHERE session_id = ?1")
        .bind(&sid)
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(runs, 1, "losers must leave no claim behind");
    wait_until(|| gw.call_count() == 1).await;
    gw.release();
    wait_terminal(&o, &sid, &accepted[0].turn_id).await;
    Arc::into_inner(o).unwrap().shutdown().await.unwrap();
}
