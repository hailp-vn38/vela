use super::limits::Limits;
use std::{
    sync::Arc,
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};
use wiki::{Access, ToolError, ToolResult};

fn done() -> Result<ToolResult, ToolError> {
    Err(ToolError::Unavailable)
}

#[tokio::test]
async fn call_times_out_and_cancels() {
    let limits = Limits::new(1, Duration::from_millis(50));
    let seen = Arc::new(std::sync::Mutex::new(None));
    let slot = seen.clone();
    let result = limits
        .run(Access::ReadOnly, |ctx| async move {
            *slot.lock().unwrap() = Some(ctx.cancel.clone());
            tokio::time::sleep(Duration::from_secs(30)).await;
            done()
        })
        .await;
    assert_eq!(result, Err(ToolError::Timeout));
    assert!(seen.lock().unwrap().as_ref().unwrap().is_cancelled());
}

#[tokio::test]
async fn concurrency_limit_is_enforced() {
    let limits = Limits::new(2, Duration::from_secs(5));
    let running = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let mut calls = Vec::new();
    for _ in 0..6 {
        let (limits, running, peak) = (limits.clone(), running.clone(), peak.clone());
        calls.push(tokio::spawn(async move {
            limits
                .run(Access::ReadOnly, |_| async move {
                    let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(now, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(40)).await;
                    running.fetch_sub(1, Ordering::SeqCst);
                    done()
                })
                .await
        }));
    }
    for call in calls {
        call.await.unwrap().unwrap_err();
    }
    assert_eq!(peak.load(Ordering::SeqCst), 2);
}
