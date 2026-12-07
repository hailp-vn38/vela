use super::support::*;
use orchestrator::test_support::ScriptedGateway;
use orchestrator::{GatewayError, RunStatus};
use sqlx::Row;

const SPLIT: &str = "Break the remaining work into smaller steps";

#[tokio::test]
async fn llm_attempt_recorded() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_stream_text(&["hello ", "world"]);
    gw.push_error(GatewayError::Stalled);
    let mut agents = Env::agents();
    agents[0].limits.fast_retries = 0;
    let o = env.build_with(env.config(), agents, &gw).await;
    let s = o.sessions();
    let sid = s.create(&alice(), "root").await.unwrap();

    let t1 = s.submit(&alice(), &sid, "turn 1").await.unwrap();
    let r1 = wait_terminal(&o, &sid, &t1.turn_id).await;
    assert_eq!(r1.status, RunStatus::Completed);
    let t2 = s.submit(&alice(), &sid, "turn 2").await.unwrap();
    let r2 = wait_terminal(&o, &sid, &t2.turn_id).await;
    assert_eq!(r2.status, RunStatus::WaitingRetry);
    o.shutdown().await.unwrap();

    let mut conn = env.sql().await;
    let rows = sqlx::query(
        "SELECT step, first_byte_ms, last_activity_ms, chars_received, outcome \
         FROM llm_attempts ORDER BY rowid",
    )
    .fetch_all(&mut conn)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].get::<i64, _>("step"), 1);
    assert!(rows[0].get::<Option<i64>, _>("first_byte_ms").is_some());
    assert!(rows[0].get::<Option<i64>, _>("last_activity_ms").is_some());
    assert_eq!(rows[0].get::<i64, _>("chars_received"), 11);
    assert_eq!(rows[0].get::<String, _>("outcome"), "completed");
    assert_eq!(rows[1].get::<i64, _>("step"), 1);
    assert!(rows[1].get::<Option<i64>, _>("first_byte_ms").is_none());
    assert_eq!(rows[1].get::<i64, _>("chars_received"), 0);
    assert_eq!(rows[1].get::<String, _>("outcome"), "PROVIDER_STALLED");
}

#[tokio::test]
async fn fast_retry_then_success() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_error(GatewayError::Timeout);
    gw.push_error(GatewayError::Transport);
    gw.push_text("recovered on third try");
    let o = env.build(&gw).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();

    tokio::time::pause();
    let t = o.sessions().submit(&alice(), &sid, "hello").await.unwrap();
    let r = wait_terminal(&o, &sid, &t.turn_id).await;
    assert_eq!(r.status, RunStatus::Completed);
    assert_eq!(r.output.as_deref(), Some("recovered on third try"));
    assert_eq!(r.attempt, 0, "must complete within the same run attempt");
    assert_eq!(gw.call_count(), 3);
    o.shutdown().await.unwrap();

    let mut conn = env.sql().await;
    let outcomes: Vec<String> = sqlx::query("SELECT outcome FROM llm_attempts ORDER BY rowid")
        .fetch_all(&mut conn)
        .await
        .unwrap()
        .into_iter()
        .map(|r| r.get(0))
        .collect();
    assert_eq!(
        outcomes,
        ["PROVIDER_TIMEOUT", "PROVIDER_UNAVAILABLE", "completed"]
    );
}

#[tokio::test]
async fn split_guidance_after_two_limits() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_error(GatewayError::RequestLimitExceeded);
    gw.push_error(GatewayError::RequestLimitExceeded);
    gw.push_text("concise summary");
    let o = env.build(&gw).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();

    tokio::time::pause();
    let t = o
        .sessions()
        .submit(&alice(), &sid, "write a huge report")
        .await
        .unwrap();
    let r = wait_terminal(&o, &sid, &t.turn_id).await;
    assert_eq!(r.status, RunStatus::Completed);
    assert_eq!(r.output.as_deref(), Some("concise summary"));

    let reqs = gw.requests();
    assert_eq!(reqs.len(), 3);
    let has_split = |i: usize| reqs[i].messages.iter().any(|m| m.text.contains(SPLIT));
    assert!(
        !has_split(0) && !has_split(1),
        "guidance only after two limits"
    );
    assert!(has_split(2), "third attempt must carry split guidance");
    let hist = history_texts(&o, &sid).await;
    assert!(
        hist.iter().all(|(_, text)| !text.contains(SPLIT)),
        "{hist:?}"
    );
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn fast_retry_cancelled() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_error(GatewayError::Timeout);
    gw.push_text("should not be reached");
    let o = env.build(&gw).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();

    let t = o
        .sessions()
        .submit(&alice(), &sid, "cancel me")
        .await
        .unwrap();
    wait_until(|| gw.call_count() == 1).await;
    // The worker is now in the 5s sleep of the first fast retry.
    o.sessions().cancel(&alice(), &sid).await.unwrap();
    let r = wait_terminal(&o, &sid, &t.turn_id).await;
    assert_eq!(r.status, RunStatus::Cancelled);
    assert_eq!(
        gw.call_count(),
        1,
        "cancel during the sleep must abort the fast retry"
    );
    o.shutdown().await.unwrap();
}
