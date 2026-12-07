use super::support::*;

#[tokio::test]
async fn followup_during_waiting() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_error(GatewayError::Auth);
    gw.push_text("first turn completed after resume");
    gw.push_text("followup turn completed");

    let mut cfg = env.config(vec![env.root(&[])]);
    cfg.set_fast_retries(0);
    let (o, sid) = root_session(&env, cfg, &gw, vec![]).await;

    let t1 = o.sessions().submit(&alice(), &sid, "turn 1").await.unwrap();
    let r1_waiting = wait_terminal(&o, &sid, &t1.turn_id).await;
    assert_eq!(r1_waiting.status, RunStatus::WaitingUser);

    // Trong lúc đang ở trạng thái chờ, submit trực tiếp nhận SESSION_BUSY từ unique index.
    let busy = o
        .sessions()
        .submit(&alice(), &sid, "followup")
        .await
        .unwrap_err();
    assert_eq!(busy.code(), orchestrator::ErrorCode::SessionBusy);

    // Khi resume_waiting chạy xong turn 1, follow-up submit chạy tiếp bình thường.
    o.sessions().resume_waiting(&alice(), &sid).await.unwrap();
    let started = std::time::Instant::now();
    let r1_done = loop {
        let res = o
            .sessions()
            .result(&alice(), &sid, &t1.turn_id)
            .await
            .unwrap();
        if res.status.is_terminal() {
            break res;
        }
        assert!(started.elapsed() < Duration::from_secs(10), "turn 1 stuck");
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert_eq!(r1_done.status, RunStatus::Completed);
    assert_eq!(
        r1_done.output.as_deref(),
        Some("first turn completed after resume")
    );

    let r2 = run_turn(&o, &sid, "followup").await;
    assert_eq!(r2.status, RunStatus::Completed);
    assert_eq!(r2.output.as_deref(), Some("followup turn completed"));
    o.shutdown().await.unwrap();
}
