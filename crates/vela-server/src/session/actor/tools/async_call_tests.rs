use super::*;
use crate::{
    config::{McpResultDelivery, MemorySectionConfig},
    providers::llm::ChatMessage,
    services::memory::{DeviceKind, MemoryCore, MemoryMode, MemoryScope, RecallQuery},
    session::SessionMemory,
    tools::{builtin::BuiltinTool, outcome::ToolOutcome},
};
use std::{
    future::pending,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::oneshot;

fn call(id: &str, name: &str) -> ToolCall {
    ToolCall {
        id: id.to_owned(),
        name: name.to_owned(),
        arguments: serde_json::json!({}),
        signature: None,
    }
}

fn batch(actor: &SessionActor, calls: Vec<ToolCall>, next: usize) -> ToolBatchState {
    let targets = vec![None; calls.len()];
    ToolBatchState {
        generation: actor.generation,
        calls,
        targets,
        completed_calls: Vec::new(),
        next,
        results: Vec::new(),
        direct_response: None,
        in_flight: None,
        delivery: McpResultDelivery::Silent,
    }
}

fn results(actor: &SessionActor) -> Vec<(String, serde_json::Value)> {
    actor
        .llm_messages
        .iter()
        .filter_map(|message| match message {
            ChatMessage::ToolResult {
                tool_call_id,
                content,
            } => Some((
                tool_call_id.clone(),
                serde_json::from_str(content).expect("tool result is JSON"),
            )),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn budget_timeout_returns_the_spec_code_and_round_dispatches_its_next_call() {
    let mut actor = tests::session_with_external_mcp(Default::default());
    actor.begin_active_turn().expect("active turn admitted");
    actor
        .commit_user_text("run both calls".to_owned())
        .expect("text belongs to the turn");
    actor.tool_batch = Some(batch(
        &actor,
        vec![call("first", "system_slow"), call("second", "missing.tool")],
        1,
    ));

    actor.spawn_tool_call(
        call("first", "system_slow"),
        AsyncCallSpec {
            budget: Duration::from_millis(5),
            origin: CallOrigin::Host(crate::tools::outcome::ToolSource::System),
            unavailable: "system_tool_unavailable",
            timed_out: "test_round_timeout",
        },
        async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            ToolOutcome::from_server_json(serde_json::json!({"late": true}), 512)
        },
    );

    tokio::time::timeout(Duration::from_secs(2), async {
        while actor.tool_batch.is_some() {
            actor.drain_async_call_completions();
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("timeout completion is processed and the round continues");

    let completed = results(&actor);
    assert_eq!(completed.len(), 2);
    assert_eq!(completed[0].0, "first");
    assert_eq!(completed[0].1["code"], "test_round_timeout");
    assert_eq!(completed[1].0, "second");
    assert_eq!(completed[1].1["code"], "unknown_tool");
}

#[tokio::test]
async fn memory_write_timeout_is_unknown_without_a_receipt_and_round_continues() {
    let mut actor = tests::session_with_external_mcp(Default::default());
    let vault_dir =
        std::env::temp_dir().join(format!("voice-memory-timeout-{}", uuid::Uuid::new_v4()));
    let _vault = TempMemoryVault(vault_dir.clone());
    let core = Arc::new(
        MemoryCore::open(&MemorySectionConfig {
            enabled: true,
            vault_dir,
            ..MemorySectionConfig::default()
        })
        .expect("the Memory vault opens"),
    );
    let scope = MemoryScope::for_device("memory-timeout-device", DeviceKind::Physical);
    let handle = core.context(&scope).await;
    actor = actor.with_session_memory(Some(SessionMemory {
        core: core.clone(),
        scope: scope.clone(),
        mode: MemoryMode::ReadWrite,
        device_db_id: 1,
        handle,
    }));
    core.stall_next_commit_for_test(Duration::from_millis(250));

    actor.begin_active_turn().expect("active turn admitted");
    actor
        .commit_user_text("remember this while the write stalls".to_owned())
        .expect("text belongs to the turn");
    let mut memory_call = call("memory", "server_memory_remember");
    memory_call.arguments = serde_json::json!({
        "title": "Violet comet",
        "hook": "A note about a violet comet",
        "body": "The violet comet returns in autumn.",
        "kind": "user"
    });
    actor.tool_batch = Some(batch(
        &actor,
        vec![memory_call.clone(), call("sibling", "missing.tool")],
        1,
    ));
    actor.execute_memory_tool(memory_call, Duration::from_millis(10));

    tokio::time::timeout(Duration::from_secs(2), async {
        while actor.tool_batch.is_some() {
            actor.drain_async_call_completions();
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("memory timeout completes and the round continues");

    let completed = results(&actor);
    assert_eq!(completed.len(), 2);
    assert_eq!(completed[0].1["code"], "memory_outcome_unknown");
    assert_eq!(completed[1].0, "sibling");
    assert_eq!(completed[1].1["code"], "unknown_tool");

    tokio::time::timeout(Duration::from_secs(1), async {
        while !core.commit_stall_active_for_test() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the detached write reaches the actual MemoryCore commit stall");
    assert!(actor.memory_receipt_turn.is_none());

    let recalled = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Ok(result) = core
                .recall(
                    &scope,
                    RecallQuery {
                        text: "violet comet".to_owned(),
                        limit: 5,
                    },
                )
                .await
                && !result.items.is_empty()
            {
                break result;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the detached MemoryCore write completes after the tool timeout");
    assert_eq!(recalled.items[0].title, "Violet comet");
}

struct TempMemoryVault(PathBuf);

impl Drop for TempMemoryVault {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn reminder_timeout_is_unknown_and_round_continues() {
    let mut actor = tests::session_with_external_mcp(Default::default());
    actor.begin_active_turn().expect("active turn admitted");
    actor
        .commit_user_text("set a reminder while the call stalls".to_owned())
        .expect("text belongs to the turn");
    actor.tool_batch = Some(batch(
        &actor,
        vec![
            call("reminder", "server_create_reminder"),
            call("sibling", "missing.tool"),
        ],
        1,
    ));

    actor.spawn_tool_call(
        call("reminder", "server_create_reminder"),
        AsyncCallSpec {
            budget: Duration::from_millis(5),
            origin: CallOrigin::Builtin(BuiltinTool::Reminder),
            unavailable: "reminder_unavailable",
            timed_out: "reminder_outcome_unknown",
        },
        async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            ToolOutcome::from_server_json(serde_json::json!({"created": true}), 512)
        },
    );

    tokio::time::timeout(Duration::from_secs(2), async {
        while actor.tool_batch.is_some() {
            actor.drain_async_call_completions();
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("reminder timeout completes and the round continues");

    let completed = results(&actor);
    assert_eq!(completed.len(), 2);
    assert_eq!(completed[0].1["code"], "reminder_outcome_unknown");
    assert_eq!(completed[1].0, "sibling");
    assert_eq!(completed[1].1["code"], "unknown_tool");
}

struct DropSignal(Option<oneshot::Sender<()>>);

impl Drop for DropSignal {
    fn drop(&mut self) {
        if let Some(sender) = self.0.take() {
            let _ = sender.send(());
        }
    }
}

#[tokio::test]
async fn cancelling_the_turn_drops_work_without_sending_a_completion() {
    let mut actor = tests::session_with_external_mcp(Default::default());
    actor.begin_active_turn().expect("active turn admitted");
    actor
        .commit_user_text("wait until cancelled".to_owned())
        .expect("text belongs to the turn");
    let call = call("cancelled", "system_slow");
    actor.tool_batch = Some(batch(&actor, vec![call.clone()], 1));

    let (started_tx, started_rx) = oneshot::channel();
    let (dropped_tx, dropped_rx) = oneshot::channel();
    actor.spawn_tool_call(
        call,
        AsyncCallSpec {
            budget: Duration::from_secs(5),
            origin: CallOrigin::Host(crate::tools::outcome::ToolSource::Knowledge),
            unavailable: "unavailable",
            timed_out: "timeout",
        },
        async move {
            let _drop = DropSignal(Some(dropped_tx));
            let _ = started_tx.send(());
            pending::<ToolOutcome>().await
        },
    );
    started_rx.await.expect("async work started");

    let cancellation = actor
        .turn
        .as_ref()
        .expect("turn is active")
        .cancellation
        .clone();
    cancellation.cancel();
    actor.cancel_tool_turn();
    tokio::time::timeout(Duration::from_secs(1), dropped_rx)
        .await
        .expect("cancelled work is dropped")
        .expect("drop signal sent");

    assert!(actor.tool_batch.is_none());
    assert!(actor.async_calls.try_recv().is_err());
}

#[tokio::test]
async fn completion_with_a_wrong_generation_or_call_id_is_ignored() {
    let mut actor = tests::session_with_external_mcp(Default::default());
    actor.begin_active_turn().expect("active turn admitted");
    actor
        .commit_user_text("wait for one call".to_owned())
        .expect("text belongs to the turn");
    let call = call("expected", "system_slow");
    actor.tool_batch = Some(batch(&actor, vec![call.clone()], 1));

    let (started_tx, started_rx) = oneshot::channel();
    let (dropped_tx, dropped_rx) = oneshot::channel();
    actor.spawn_tool_call(
        call,
        AsyncCallSpec {
            budget: Duration::from_secs(5),
            origin: CallOrigin::Host(crate::tools::outcome::ToolSource::System),
            unavailable: "unavailable",
            timed_out: "timeout",
        },
        async move {
            let _drop = DropSignal(Some(dropped_tx));
            let _ = started_tx.send(());
            pending::<ToolOutcome>().await
        },
    );
    started_rx.await.expect("async work started");

    let turn_id = actor.current_turn_id().expect("turn is active");
    for completion in [
        AsyncCallCompletion {
            turn_id,
            generation: actor.generation.wrapping_add(1),
            call_id: "expected".to_owned(),
            origin: CallOrigin::Host(crate::tools::outcome::ToolSource::System),
            outcome: ToolOutcome::failed("late"),
        },
        AsyncCallCompletion {
            turn_id,
            generation: actor.generation,
            call_id: "wrong-id".to_owned(),
            origin: CallOrigin::Host(crate::tools::outcome::ToolSource::System),
            outcome: ToolOutcome::failed("late"),
        },
    ] {
        actor
            .async_calls_tx
            .try_send(completion)
            .expect("mailbox has room");
        actor.drain_async_call_completions();
        let batch = actor.tool_batch.as_ref().expect("round remains active");
        assert!(batch.completed_calls.is_empty());
        assert!(batch.in_flight.is_some());
    }
    assert!(results(&actor).is_empty());

    actor
        .turn
        .as_ref()
        .expect("turn is active")
        .cancellation
        .cancel();
    actor.cancel_tool_turn();
    tokio::time::timeout(Duration::from_secs(1), dropped_rx)
        .await
        .expect("cancelled work is dropped")
        .expect("drop signal sent");
}

#[tokio::test]
async fn no_active_turn_does_not_start_async_work_or_enqueue_a_completion() {
    let mut actor = tests::session_with_external_mcp(Default::default());
    let work_started = Arc::new(AtomicBool::new(false));
    actor.tool_batch = Some(batch(&actor, vec![call("unavailable", "system_slow")], 1));
    let work_started_in_future = Arc::clone(&work_started);

    actor.spawn_tool_call(
        call("unavailable", "system_slow"),
        AsyncCallSpec {
            budget: Duration::from_secs(5),
            origin: CallOrigin::Host(crate::tools::outcome::ToolSource::System),
            unavailable: "test_unavailable",
            timed_out: "timeout",
        },
        async move {
            work_started_in_future.store(true, Ordering::SeqCst);
            ToolOutcome::from_server_json(serde_json::json!({"started": true}), 512)
        },
    );

    assert!(!work_started.load(Ordering::SeqCst));
    assert!(actor.async_calls.try_recv().is_err());
    assert!(actor.tool_batch.is_none());
}

#[test]
fn unavailable_runtime_records_the_spec_unavailable_code() {
    let mut actor = tests::session_with_external_mcp(Default::default());
    actor.begin_active_turn().expect("active turn admitted");
    actor
        .commit_user_text("call without a runtime".to_owned())
        .expect("text belongs to the turn");
    actor.tool_batch = Some(batch(&actor, vec![call("unavailable", "system_slow")], 1));

    actor.spawn_tool_call(
        call("unavailable", "system_slow"),
        AsyncCallSpec {
            budget: Duration::from_secs(5),
            origin: CallOrigin::Host(crate::tools::outcome::ToolSource::System),
            unavailable: "test_unavailable",
            timed_out: "timeout",
        },
        async { ToolOutcome::from_server_json(serde_json::json!({"started": true}), 512) },
    );

    let completed = results(&actor);
    assert_eq!(completed.len(), 1);
    assert_eq!(completed[0].1["code"], "test_unavailable");
}
