use super::support::*;
use orchestrator::test_support::ScriptedGateway;
use orchestrator::{CallerContext, ErrorCode, GatewayError, MessageRole, PageRequest, RunStatus};

#[tokio::test]
async fn history_cursor_is_bound_to_its_session_and_pages_are_stable() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let o = env.build(&gw).await;
    let s = o.sessions();
    let a = s.create(&alice(), "root").await.unwrap();
    let b = s.create(&alice(), "root").await.unwrap();
    for i in 0..3 {
        let t = s.submit(&alice(), &a, &format!("a{i}")).await.unwrap();
        wait_terminal(&o, &a, &t.turn_id).await;
    }
    let t = s.submit(&alice(), &b, "b0").await.unwrap();
    wait_terminal(&o, &b, &t.turn_id).await;

    // page_size = 3 clamps the large limit; six messages make two pages.
    let p1 = s
        .history(&alice(), &a, PageRequest::first(1000))
        .await
        .unwrap();
    assert_eq!(p1.items.len(), 3);
    let cursor = p1.next_cursor.clone().expect("more pages");
    let p2 = s
        .history(&alice(), &a, PageRequest::after(&cursor, 1000))
        .await
        .unwrap();
    assert_eq!(p2.items.len(), 3);
    assert!(p2.next_cursor.is_none());
    let all: Vec<_> = p1.items.iter().chain(&p2.items).collect();
    let seqs: Vec<u64> = all.iter().map(|m| m.sequence).collect();
    assert_eq!(seqs, vec![1, 2, 3, 4, 5, 6]);
    assert_eq!(
        all.iter().filter(|m| m.role == MessageRole::User).count(),
        3
    );

    // A cursor of session A is useless for session B, and junk cursors are rejected.
    let e = s
        .history(&alice(), &b, PageRequest::after(&cursor, 10))
        .await
        .unwrap_err();
    assert_eq!(e.code(), ErrorCode::InvalidInput);
    for junk in ["", "zz", "00", "6831|x"] {
        let e = s
            .history(&alice(), &a, PageRequest::after(junk, 10))
            .await
            .unwrap_err();
        assert_eq!(e.code(), ErrorCode::InvalidInput, "{junk:?}");
    }
    // A cursor is not an authorization token.
    let mallory = CallerContext::new("mallory", "ws1");
    let e = s
        .history(&mallory, &a, PageRequest::after(&cursor, 10))
        .await
        .unwrap_err();
    assert_eq!(e.code(), ErrorCode::PermissionDenied);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn unauthorized_access_is_denied_on_every_operation() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let o = env.build(&gw).await;
    let s = o.sessions();
    let sid = s.create(&alice(), "root").await.unwrap();
    let t = s.submit(&alice(), &sid, "secret plan").await.unwrap();
    wait_terminal(&o, &sid, &t.turn_id).await;
    let calls = gw.call_count();

    for intruder in [
        CallerContext::new("bob", "ws1"),
        CallerContext::new("alice", "other-workspace"),
    ] {
        let denied = ErrorCode::PermissionDenied;
        let history = s.history(&intruder, &sid, PageRequest::first(10)).await;
        assert_eq!(history.unwrap_err().code(), denied);
        let result = s.result(&intruder, &sid, &t.turn_id).await;
        assert_eq!(result.unwrap_err().code(), denied);
        let submit = s.submit(&intruder, &sid, "hijack").await;
        assert_eq!(submit.unwrap_err().code(), denied);
    }
    assert_eq!(
        gw.call_count(),
        calls,
        "denied submit must not reach the model"
    );
    assert_eq!(
        history_texts(&o, &sid).await.len(),
        2,
        "no hijack input persisted"
    );

    let missing = s.history(&alice(), "no-such", PageRequest::first(1)).await;
    assert_eq!(missing.unwrap_err().code(), ErrorCode::NotFound);
    let no_turn = s.result(&alice(), &sid, "no-such-turn").await;
    assert_eq!(no_turn.unwrap_err().code(), ErrorCode::NotFound);
    assert_eq!(
        s.create(&alice(), "ghost").await.unwrap_err().code(),
        ErrorCode::NotFound
    );
    // A subagent-only agent cannot be a root session.
    assert_eq!(
        s.create(&alice(), "sub").await.unwrap_err().code(),
        ErrorCode::PermissionDenied
    );
    let blank = s.submit(&alice(), &sid, "   ").await;
    assert_eq!(blank.unwrap_err().code(), ErrorCode::InvalidInput);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn provider_failure_ends_run_with_sanitized_code_and_frees_the_session() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_error(GatewayError::InvalidRequest);
    gw.push_error(GatewayError::Auth);
    let o = env.build(&gw).await;
    let s = o.sessions();
    let sid = s.create(&alice(), "root").await.unwrap();

    let t1 = s.submit(&alice(), &sid, "x").await.unwrap();
    let r1 = wait_terminal(&o, &sid, &t1.turn_id).await;
    assert_eq!(r1.status, RunStatus::Failed);
    assert_eq!(r1.output, None);
    let e = r1.error.unwrap();
    assert_eq!(e.code, "PROVIDER_INVALID_REQUEST");
    assert!(!e.message.contains("sk-"));

    let t2 = s.submit(&alice(), &sid, "y").await.unwrap();
    let r2 = wait_terminal(&o, &sid, &t2.turn_id).await;
    assert_eq!(r2.status, RunStatus::WaitingUser);
    assert_eq!(r2.error.unwrap().code, "PROVIDER_AUTH_FAILED");

    // Failures create no assistant message.
    let hist = history_texts(&o, &sid).await;
    assert!(
        hist.iter().all(|(r, _)| *r == MessageRole::User),
        "{hist:?}"
    );
    o.shutdown().await.unwrap();
}
