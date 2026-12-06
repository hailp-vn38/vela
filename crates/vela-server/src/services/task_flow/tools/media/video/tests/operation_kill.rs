use super::*;

#[tokio::test]
async fn kill_while_running() {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let prompt_path = dir.path().join("prompt.md");
    std::fs::write(&prompt_path, "You are a media creator.").unwrap();
    let store_dir = dir.path().join("orch_store");

    let backend = Arc::new(DurablePhase4Backend::new(
        SubmittingReconciliation::Unreadable,
    ));
    let vid_tool = VideoCreateTool::new(backend.clone()).into_host_tool();
    let session_id = seed_crashed_video_invocation(
        &store_dir,
        &prompt_path,
        vid_tool.clone(),
        "running",
        Some(0),
        Some("sess-run-1"),
        0,
        None,
        None,
    )
    .await;

    let (orch, res, arts) =
        reopen_and_wait_turn(&store_dir, &prompt_path, vid_tool, &session_id).await;
    assert_eq!(res.status, orchestrator_agent_rs::RunStatus::Completed);
    assert_eq!(
        backend.submit_calls.load(Ordering::SeqCst),
        0,
        "must not submit a second time when op is already running"
    );
    assert_eq!(backend.resume_calls.load(Ordering::SeqCst), 1);
    assert_eq!(arts.len(), 1);
    orch.shutdown().await.unwrap();
}

#[tokio::test]
async fn transient_resume_failure_waits_instead_of_failing_the_operation() {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let prompt_path = dir.path().join("prompt.md");
    std::fs::write(&prompt_path, "You are a media creator.").unwrap();
    let store_dir = dir.path().join("orch_store");

    let backend = Arc::new(DurablePhase4Backend::new(
        SubmittingReconciliation::Unreadable,
    ));
    backend.resume_transient_failures.store(1, Ordering::SeqCst);
    let vid_tool = VideoCreateTool::new(backend.clone()).into_host_tool();
    let session_id = seed_crashed_video_invocation(
        &store_dir,
        &prompt_path,
        vid_tool.clone(),
        "running",
        Some(0),
        Some("sess-run-1"),
        0,
        None,
        None,
    )
    .await;

    let (orch, res, _) =
        reopen_and_wait_turn(&store_dir, &prompt_path, vid_tool, &session_id).await;
    assert_eq!(
        res.status,
        orchestrator_agent_rs::RunStatus::WaitingRetry,
        "{res:?}"
    );

    let caller = orchestrator_agent_rs::CallerContext::new("owner1", "ws1");
    orch.resume_waiting(&caller, &session_id).await.unwrap();
    let mut finished = None;
    for _ in 0..500 {
        let r = orch
            .result(&caller, &session_id, "turn-crash")
            .await
            .unwrap();
        if r.status == orchestrator_agent_rs::RunStatus::Completed {
            finished = Some(r);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(finished.is_some(), "the retried attempt must complete");
    assert_eq!(backend.resume_calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        backend.submit_calls.load(Ordering::SeqCst),
        0,
        "a transient failure must not create a second video"
    );
    orch.shutdown().await.unwrap();
}

#[tokio::test]
async fn kill_while_downloading() {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let prompt_path = dir.path().join("prompt.md");
    std::fs::write(&prompt_path, "You are a media creator.").unwrap();
    let store_dir = dir.path().join("orch_store");

    let backend = Arc::new(DurablePhase4Backend::new(
        SubmittingReconciliation::Unreadable,
    ));
    let vid_tool = VideoCreateTool::new(backend.clone()).into_host_tool();
    let session_id = seed_crashed_video_invocation(
        &store_dir,
        &prompt_path,
        vid_tool.clone(),
        "downloading",
        Some(0),
        Some("sess-dl-1"),
        0,
        None,
        None,
    )
    .await;

    let (orch, res, arts) =
        reopen_and_wait_turn(&store_dir, &prompt_path, vid_tool, &session_id).await;
    assert_eq!(res.status, orchestrator_agent_rs::RunStatus::Completed);
    assert_eq!(backend.submit_calls.load(Ordering::SeqCst), 0);
    assert_eq!(backend.resume_calls.load(Ordering::SeqCst), 0);
    assert_eq!(backend.download_calls.load(Ordering::SeqCst), 1);
    assert_eq!(arts.len(), 1, "must produce exactly one artifact");
    orch.shutdown().await.unwrap();
}

#[tokio::test]
async fn kill_while_submitting_sent() {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let prompt_path = dir.path().join("prompt.md");
    std::fs::write(&prompt_path, "You are a media creator.").unwrap();
    let store_dir = dir.path().join("orch_store");

    // Row 1: remote user turns (1) > user_turns_before (0) -> transitions to running and polls
    let backend = Arc::new(DurablePhase4Backend::new(
        SubmittingReconciliation::RemoteUserTurns(1),
    ));
    let vid_tool = VideoCreateTool::new(backend.clone()).into_host_tool();
    let session_id = seed_crashed_video_invocation(
        &store_dir,
        &prompt_path,
        vid_tool.clone(),
        "submitting",
        Some(0),
        Some("sess-sub-sent"),
        0,
        None,
        None,
    )
    .await;

    let (orch, res, arts) =
        reopen_and_wait_turn(&store_dir, &prompt_path, vid_tool, &session_id).await;
    assert_eq!(res.status, orchestrator_agent_rs::RunStatus::Completed);
    assert_eq!(
        backend.submit_calls.load(Ordering::SeqCst),
        0,
        "already sent turn must transition to running without re-submitting"
    );
    assert_eq!(backend.resume_calls.load(Ordering::SeqCst), 1);
    assert_eq!(arts.len(), 1);
    orch.shutdown().await.unwrap();
}

#[tokio::test]
async fn kill_while_submitting_not_sent() {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let prompt_path = dir.path().join("prompt.md");
    std::fs::write(&prompt_path, "You are a media creator.").unwrap();
    let store_dir = dir.path().join("orch_store");

    // Row 2: remote user turns (0) == user_turns_before (0) -> re-submit with the same session
    let backend = Arc::new(DurablePhase4Backend::new(
        SubmittingReconciliation::RemoteUserTurns(0),
    ));
    let vid_tool = VideoCreateTool::new(backend.clone()).into_host_tool();
    let session_id = seed_crashed_video_invocation(
        &store_dir,
        &prompt_path,
        vid_tool.clone(),
        "submitting",
        Some(0),
        Some("sess-sub-unsent"),
        0,
        None,
        None,
    )
    .await;

    let (orch, res, arts) =
        reopen_and_wait_turn(&store_dir, &prompt_path, vid_tool, &session_id).await;
    assert_eq!(res.status, orchestrator_agent_rs::RunStatus::Completed);
    assert_eq!(backend.submit_calls.load(Ordering::SeqCst), 1);
    assert_eq!(backend.resume_calls.load(Ordering::SeqCst), 0);
    assert_eq!(
        backend
            .seen_submit_remote_session_ids
            .lock()
            .unwrap()
            .as_slice(),
        &[Some("sess-sub-unsent".to_string())]
    );
    assert_eq!(arts.len(), 1);
    orch.shutdown().await.unwrap();
}

#[tokio::test]
async fn kill_while_submitting_unreadable() {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let prompt_path = dir.path().join("prompt.md");
    std::fs::write(&prompt_path, "You are a media creator.").unwrap();
    let store_dir = dir.path().join("orch_store");

    // Row 3: unreadable history -> returns TOOL_OUTCOME_UNKNOWN -> run stays Interrupted
    let backend = Arc::new(DurablePhase4Backend::new(
        SubmittingReconciliation::Unreadable,
    ));
    let vid_tool = VideoCreateTool::new(backend.clone()).into_host_tool();
    let session_id = seed_crashed_video_invocation(
        &store_dir,
        &prompt_path,
        vid_tool.clone(),
        "submitting",
        Some(0),
        Some("sess-sub-unreadable"),
        0,
        None,
        None,
    )
    .await;

    let (orch, res, arts) =
        reopen_and_wait_turn(&store_dir, &prompt_path, vid_tool, &session_id).await;
    assert_eq!(res.status, orchestrator_agent_rs::RunStatus::Interrupted);
    assert_eq!(
        res.error.as_ref().map(|e| e.code.as_str()),
        Some("TOOL_OUTCOME_UNKNOWN")
    );
    assert_eq!(backend.submit_calls.load(Ordering::SeqCst), 0);
    assert_eq!(backend.resume_calls.load(Ordering::SeqCst), 0);
    assert!(arts.is_empty());
    orch.shutdown().await.unwrap();
}
