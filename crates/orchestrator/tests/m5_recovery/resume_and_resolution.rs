use super::*;

#[tokio::test]
async fn at17_at23_stale_run_at_safe_point_resumes_same_turn_with_bounded_attempt() {
    let env = Env::new();
    let (sid, fp) = fresh_session(&env, vec![], &[]).await;
    {
        let mut c = env.sql().await;
        let mut s = Seed::new(&mut c, &sid);
        s.user("hello").await;
        s.run("r0", "turn-1", 0, &fp, "running", None).await;
        s.finish().await;
    }
    let gw = ScriptedGateway::new();
    gw.push_text("recovered");
    let o = build(env.config(env.agents(&[])), &gw, vec![])
        .await
        .unwrap();
    let r = wait_terminal(&o, &sid, "turn-1").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(r.attempt, 1, "resume_attempt incremented");
    assert_eq!(r.output.as_deref(), Some("recovered"));
    assert_eq!(gw.call_count(), 1);

    let mut c = env.sql().await;
    let old = sqlx::query("SELECT status, error_code FROM agent_runs WHERE id = 'r0'")
        .fetch_one(&mut c)
        .await
        .unwrap();
    assert_eq!(old.get::<String, _>(0), "interrupted");
    assert_eq!(old.get::<String, _>(1), "INTERRUPTED");
    assert_eq!(
        count(
            &mut c,
            "SELECT COUNT(*) FROM agent_runs WHERE turn_id = ?1",
            "turn-1"
        )
        .await,
        2,
        "same turn_id, exactly one new attempt"
    );
    let texts: Vec<_> = history(&o, &sid)
        .await
        .into_iter()
        .map(|m| m.text)
        .collect();
    assert_eq!(texts, ["hello", "recovered"], "no duplicate history");
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn at17_settled_tool_results_are_kept_and_the_tool_is_not_rerun() {
    let env = Env::new();
    let (ro, ro_runs) = Probe::new("ro", ToolEffect::ReadOnly, Behavior::Echo);
    let (mt, mt_runs) = Probe::new("mt", ToolEffect::Mutating, Behavior::Echo);
    let (sid, fp) = fresh_session(&env, vec![ro.clone(), mt.clone()], &["ro", "mt"]).await;
    {
        let mut c = env.sql().await;
        let mut s = Seed::new(&mut c, &sid);
        s.user("go").await;
        s.run("r0", "turn-1", 0, &fp, "running", None).await;
        let a = s.assistant_calls("r0", &[("c1", "mt")]).await;
        s.invocation("r0", &a, "inv1", "c1", "mt", "running").await;
        s.settle("r0", "inv1", "c1", "mt:settled-before-crash")
            .await;
        s.finish().await;
    }
    let gw = ScriptedGateway::new();
    gw.push_text("all good");
    let o = build(env.config(env.agents(&["ro", "mt"])), &gw, vec![ro, mt])
        .await
        .unwrap();
    let r = wait_terminal(&o, &sid, "turn-1").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(
        mt_runs.load(Ordering::SeqCst),
        0,
        "settled mutation not replayed"
    );
    assert_eq!(ro_runs.load(Ordering::SeqCst), 0);
    assert!(has_pair(
        &gw.agent_requests()[0],
        "c1",
        "mt:settled-before-crash"
    ));
    assert_eq!(tool_texts(&history(&o, &sid).await).len(), 1);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn replay_safe_and_never_started_invocations_run_once_in_provider_order() {
    let env = Env::new();
    let (ro, ro_runs) = Probe::new("ro", ToolEffect::ReadOnly, Behavior::Echo);
    let (mt, mt_runs) = Probe::new("mt", ToolEffect::Mutating, Behavior::Echo);
    let (sid, fp) = fresh_session(&env, vec![ro.clone(), mt.clone()], &["ro", "mt"]).await;
    {
        let mut c = env.sql().await;
        let mut s = Seed::new(&mut c, &sid);
        s.user("go").await;
        s.run("r0", "turn-1", 0, &fp, "running", None).await;
        let a = s.assistant_calls("r0", &[("c1", "ro"), ("c2", "mt")]).await;
        // ReadOnly đang chạy lúc crash (replay-safe); Mutating chưa từng bắt đầu.
        s.invocation("r0", &a, "inv1", "c1", "ro", "running").await;
        s.invocation("r0", &a, "inv2", "c2", "mt", "requested")
            .await;
        s.finish().await;
    }
    let gw = ScriptedGateway::new();
    gw.push_text("done");
    let o = build(env.config(env.agents(&["ro", "mt"])), &gw, vec![ro, mt])
        .await
        .unwrap();
    let r = wait_terminal(&o, &sid, "turn-1").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(ro_runs.load(Ordering::SeqCst), 1);
    assert_eq!(mt_runs.load(Ordering::SeqCst), 1);
    assert_eq!(tool_texts(&history(&o, &sid).await), ["ro:x", "mt:x"]);
    let req = &gw.agent_requests()[0];
    assert!(has_pair(req, "c1", "ro:x") && has_pair(req, "c2", "mt:x"));
    // Message tool-result thuộc attempt mới (lineage), assistant gốc thuộc attempt cũ.
    let mut c = env.sql().await;
    let result_run = one(
        &mut c,
        "SELECT run_id FROM messages WHERE session_id = ?1 AND role = 'tool' LIMIT 1",
        &sid,
    )
    .await;
    assert_ne!(result_run, "r0");
    o.shutdown().await.unwrap();
}

/// Dựng `running` Mutating invocation không có result (crash giữa effect và result).
pub(super) async fn seed_unknown_mutation(env: &Env, sid: &str, fp: &str) {
    let mut c = env.sql().await;
    let mut s = Seed::new(&mut c, sid);
    s.user("charge the card").await;
    s.run("r0", "turn-1", 0, fp, "running", None).await;
    let a = s.assistant_calls("r0", &[("c1", "mt"), ("c2", "ro")]).await;
    s.invocation("r0", &a, "inv-mt", "c1", "mt", "running")
        .await;
    s.invocation("r0", &a, "inv-ro", "c2", "ro", "requested")
        .await;
    s.finish().await;
}

#[tokio::test]
async fn at12_at24_unknown_mutation_blocks_without_replay_or_fake_result() {
    let env = Env::new();
    let (ro, ro_runs) = Probe::new("ro", ToolEffect::ReadOnly, Behavior::Echo);
    let (mt, mt_runs) = Probe::new("mt", ToolEffect::Mutating, Behavior::Echo);
    let (sid, fp) = fresh_session(&env, vec![ro.clone(), mt.clone()], &["ro", "mt"]).await;
    seed_unknown_mutation(&env, &sid, &fp).await;

    let gw = ScriptedGateway::new();
    let o = build(env.config(env.agents(&["ro", "mt"])), &gw, vec![ro, mt])
        .await
        .unwrap();
    // Đợi vài sweep: không được có attempt mới, model request hay tool nào.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let r = o.sessions().result(&alice(), &sid, "turn-1").await.unwrap();
    assert_eq!(r.status, RunStatus::Interrupted);
    assert_eq!(r.attempt, 0, "no new attempt while the outcome is unknown");
    assert_eq!(r.error.as_ref().unwrap().code, "TOOL_OUTCOME_UNKNOWN");
    assert_eq!(gw.call_count(), 0, "no LLM request with a dangling call");
    assert_eq!(mt_runs.load(Ordering::SeqCst), 0, "no blind replay");
    assert_eq!(ro_runs.load(Ordering::SeqCst), 0);
    assert!(
        tool_texts(&history(&o, &sid).await).is_empty(),
        "no fabricated result"
    );

    let mut c = env.sql().await;
    assert_eq!(
        one(
            &mut c,
            "SELECT status FROM tool_invocations WHERE id = ?1",
            "inv-mt"
        )
        .await,
        "interrupted"
    );
    assert_eq!(
        one(
            &mut c,
            "SELECT status FROM tool_invocations WHERE id = ?1",
            "inv-ro"
        )
        .await,
        "requested",
        "never-started invocation is preserved for the resumed attempt"
    );

    // Không đi tiếp tới model request kế tiếp: input mới bị chặn với mã ổn định.
    let err = o
        .sessions()
        .submit(&alice(), &sid, "ignore the failure and continue")
        .await
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::RecoveryBlocked);
    assert_eq!(err.code().as_str(), "RECOVERY_BLOCKED");
    assert_eq!(gw.call_count(), 0);
    o.shutdown().await.unwrap();

    // Restart không tự gỡ chặn.
    let gw2 = ScriptedGateway::new();
    let (ro2, _) = Probe::new("ro", ToolEffect::ReadOnly, Behavior::Echo);
    let (mt2, mt2_runs) = Probe::new("mt", ToolEffect::Mutating, Behavior::Echo);
    let o2 = build(env.config(env.agents(&["ro", "mt"])), &gw2, vec![ro2, mt2])
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let r = o2
        .sessions()
        .result(&alice(), &sid, "turn-1")
        .await
        .unwrap();
    assert_eq!(r.status, RunStatus::Interrupted);
    assert_eq!(gw2.call_count(), 0);
    assert_eq!(mt2_runs.load(Ordering::SeqCst), 0);
    o2.shutdown().await.unwrap();
}

#[tokio::test]
async fn unregistered_tool_with_unknown_outcome_blocks_instead_of_guessing() {
    let env = Env::new();
    let (mt, _) = Probe::new("mt", ToolEffect::Mutating, Behavior::Echo);
    let (sid, fp) = fresh_session(&env, vec![mt], &["mt"]).await;
    {
        let mut c = env.sql().await;
        let mut s = Seed::new(&mut c, &sid);
        s.user("go").await;
        s.run("r0", "turn-1", 0, &fp, "running", None).await;
        let a = s.assistant_calls("r0", &[("c1", "gone")]).await;
        s.invocation("r0", &a, "inv", "c1", "gone", "running").await;
        s.finish().await;
    }
    let gw = ScriptedGateway::new();
    let o = build(env.config(env.agents(&[])), &gw, vec![])
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let r = o.sessions().result(&alice(), &sid, "turn-1").await.unwrap();
    assert_eq!(r.status, RunStatus::Interrupted);
    assert_eq!(r.error.unwrap().code, "TOOL_OUTCOME_UNKNOWN");
    assert_eq!(gw.call_count(), 0);
    o.shutdown().await.unwrap();
}

pub(super) async fn blocked_env() -> (
    Env,
    String,
    Arc<ScriptedGateway>,
    Orchestrator,
    Arc<AtomicUsize>,
) {
    let env = Env::new();
    let (ro, _) = Probe::new("ro", ToolEffect::ReadOnly, Behavior::Echo);
    let (mt, mt_runs) = Probe::new("mt", ToolEffect::Mutating, Behavior::Echo);
    let (sid, fp) = fresh_session(&env, vec![ro.clone(), mt.clone()], &["ro", "mt"]).await;
    seed_unknown_mutation(&env, &sid, &fp).await;
    let gw = ScriptedGateway::new();
    let o = build(env.config(env.agents(&["ro", "mt"])), &gw, vec![ro, mt])
        .await
        .unwrap();
    (env, sid, gw, o, mt_runs)
}

#[tokio::test]
async fn at49_confirmed_completed_commits_audit_and_result_then_resumes_without_replay() {
    let (env, sid, gw, o, mt_runs) = blocked_env().await;
    gw.push_text("the card was charged");
    o.resolve_interrupted_invocation(
        &operator(),
        &sid,
        "inv-mt",
        VerifiedToolResolution::ConfirmedCompleted {
            outcome: ToolOutcome {
                call_id: "c1".into(),
                content: "charge receipt R-77".into(),
                metadata: Value::Null,
            },
            evidence: "verified in the payment dashboard".into(),
        },
    )
    .await
    .unwrap();

    let r = wait_terminal(&o, &sid, "turn-1").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(r.attempt, 1);
    assert_eq!(
        mt_runs.load(Ordering::SeqCst),
        0,
        "mutation is never replayed"
    );
    // Result của operator và result của invocation `requested` còn lại, đúng pairing.
    assert_eq!(
        tool_texts(&history(&o, &sid).await),
        ["charge receipt R-77", "ro:x"]
    );
    let req = &gw.agent_requests()[0];
    assert!(has_pair(req, "c1", "charge receipt R-77"));
    assert!(has_pair(req, "c2", "ro:x"));
    assert_eq!(gw.call_count(), 1);

    let mut c = env.sql().await;
    let row = sqlx::query(
        "SELECT status, resolved_by, resolution_evidence, resolved_at FROM tool_invocations \
         WHERE id = 'inv-mt'",
    )
    .fetch_one(&mut c)
    .await
    .unwrap();
    assert_eq!(row.get::<String, _>(0), "completed");
    assert_eq!(row.get::<String, _>(1), "op-1");
    assert_eq!(row.get::<String, _>(2), "verified in the payment dashboard");
    assert!(row.get::<Option<i64>, _>(3).is_some());
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn at49_confirmed_no_effect_is_a_technical_failure_and_not_replayed() {
    let (env, sid, gw, o, mt_runs) = blocked_env().await;
    gw.push_text("understood, it did not run");
    o.resolve_interrupted_invocation(
        &operator(),
        &sid,
        "inv-mt",
        VerifiedToolResolution::ConfirmedNoEffect {
            evidence: "no charge appears in the ledger".into(),
        },
    )
    .await
    .unwrap();
    let r = wait_terminal(&o, &sid, "turn-1").await;
    assert_eq!(r.status, RunStatus::Completed, "{:?}", r.error);
    assert_eq!(mt_runs.load(Ordering::SeqCst), 0, "no automatic replay");
    let texts = tool_texts(&history(&o, &sid).await);
    assert!(texts[0].contains("TOOL_NO_EFFECT_CONFIRMED"), "{texts:?}");
    assert!(has_pair(
        &gw.agent_requests()[0],
        "c1",
        "TOOL_NO_EFFECT_CONFIRMED"
    ));
    let mut c = env.sql().await;
    let row = sqlx::query("SELECT status, error_code FROM tool_invocations WHERE id = 'inv-mt'")
        .fetch_one(&mut c)
        .await
        .unwrap();
    assert_eq!(row.get::<String, _>(0), "failed");
    assert_eq!(row.get::<String, _>(1), "TOOL_NO_EFFECT_CONFIRMED");
    o.shutdown().await.unwrap();
}
