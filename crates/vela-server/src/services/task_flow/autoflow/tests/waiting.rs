use std::time::Duration;

use orchestrator::{CreateTask, ModelResponse, TaskSource, TaskStatus};

use super::{Fx, text};
use crate::services::task_flow::autoflow::{PROVIDER_RETRY_DELAY, SOURCES_SETTLE, ingest_request};

/// Within the 2h10m run budget of an `Api` Task, and longer than the old two hour cap.
const MANUAL_RUN: Duration = Duration::from_secs(2 * 3600 + 5 * 60);
const HOURS_5: Duration = Duration::from_secs(5 * 3600);

fn slow(fx: &Fx, agent: &str, source: TaskSource, run_for: Duration) -> CreateTask {
    fx.gateway.push_delayed(run_for, text("slow"));
    let mut request = CreateTask::new(format!("manual {agent}"), "work");
    request.root_agent = Some(agent.to_owned());
    request.source = source;
    request
}

#[tokio::test]
async fn copy_in_progress_waits_for_settle() {
    let fx = Fx::paused().await;
    fx.add_source("trading/smc", "a", None);
    fx.shared.sources_changed();
    fx.script_ingest();
    let handle = fx.start();

    fx.elapse(SOURCES_SETTLE - Duration::from_secs(10)).await;
    fx.assert_count("wiki_ingestor", 0).await;
    fx.elapse(Duration::from_secs(15)).await;
    fx.finished("wiki_ingestor", 1).await;
    handle.shutdown().await;
}

#[tokio::test]
async fn tool_saved_source_skips_settle() {
    let fx = Fx::new().await;
    let saved = fx.add_source("trading/smc", "saved", None);
    fx.write_source("trading/smc", "copied", None);
    fx.shared.sources_changed();
    fx.shared.source_saved(&saved);
    fx.script_ingest();
    let handle = fx.start();

    let tasks = fx.finished("wiki_ingestor", 1).await;
    assert_eq!(tasks[0].references, [saved]);
    // The hand-copied file still waits for the copy to settle.
    fx.assert_no_more("wiki_ingestor", 1, Duration::from_millis(400))
        .await;
    handle.shutdown().await;
}

#[tokio::test]
async fn running_non_wiki_task_does_not_block_ingest() {
    let fx = Fx::paused().await;
    let manual = slow(&fx, "daily_root", TaskSource::Api, HOURS_5);
    let running = fx.orchestrator.tasks().create(manual).await.unwrap();
    fx.add_source("trading/smc", "a", None);
    fx.script_ingest();
    let handle = fx.start();

    let ingests = fx.finished("wiki_ingestor", 1).await;
    assert_eq!(ingests[0].status, TaskStatus::Completed);
    let running = fx
        .orchestrator
        .tasks()
        .get(&running.id, &orchestrator::ScopeFilter::Any)
        .await
        .unwrap();
    assert!(!running.status.is_terminal());
    handle.shutdown().await;
}

#[tokio::test]
async fn voice_and_collector_tasks_do_not_block_ingest() {
    let fx = Fx::paused().await;
    let voice = slow(&fx, "daily_root", TaskSource::Voice, HOURS_5);
    fx.orchestrator.tasks().create(voice).await.unwrap();
    let collector = slow(&fx, "source_collector", TaskSource::Schedule, HOURS_5);
    fx.orchestrator.tasks().create(collector).await.unwrap();
    fx.add_source("trading/smc", "a", None);
    fx.script_ingest();
    let handle = fx.start();

    fx.finished("wiki_ingestor", 1).await;
    handle.shutdown().await;
}

#[tokio::test]
async fn manual_wiki_task_blocks_ingest_without_cap() {
    let fx = Fx::paused().await;
    let manual = slow(&fx, "wiki_root", TaskSource::Api, MANUAL_RUN);
    fx.orchestrator.tasks().create(manual).await.unwrap();
    fx.add_source("trading/smc", "a", None);
    fx.script_ingest();
    let handle = fx.start();

    // Past the two hours the flow once capped its wait at, the Task is still waited for.
    fx.elapse(MANUAL_RUN - Duration::from_secs(3 * 60)).await;
    fx.assert_count("wiki_ingestor", 0).await;
    fx.elapse(Duration::from_secs(5 * 60)).await;
    fx.finished("wiki_ingestor", 1).await;
    handle.shutdown().await;
}

#[tokio::test]
async fn restart_resumes_waiting_on_existing_task() {
    let fx = Fx::paused().await;
    let path = fx.add_source("trading/smc", "a", None);
    fx.gateway.push_delayed(
        Duration::from_secs(3600),
        ModelResponse { ..text("INGESTED") },
    );
    let existing = fx
        .orchestrator
        .tasks()
        .create(ingest_request(&path, None, &[]))
        .await
        .unwrap();
    let handle = fx.start();

    fx.elapse(Duration::from_secs(60)).await;
    fx.assert_count("wiki_ingestor", 1).await;
    fx.summarize(&path);
    fx.elapse(Duration::from_secs(3600)).await;
    let tasks = fx.finished("wiki_ingestor", 1).await;
    assert_eq!(tasks[0].id, existing.id);
    handle.shutdown().await;
}

#[tokio::test]
async fn provider_failure_retries_the_source_after_delay() {
    let fx = Fx::paused().await;
    fx.add_source("trading/smc", "a", None);
    fx.gateway
        .push_error(orchestrator::GatewayError::NotConfigured);
    fx.script_ingest();
    let handle = fx.start();
    fx.finished("wiki_ingestor", 1).await;

    fx.elapse(PROVIDER_RETRY_DELAY - Duration::from_secs(60))
        .await;
    fx.assert_count("wiki_ingestor", 1).await;
    fx.elapse(Duration::from_secs(120)).await;
    let tasks = fx.finished("wiki_ingestor", 2).await;
    assert_eq!(tasks[1].status, TaskStatus::Completed);
    handle.shutdown().await;
}

#[tokio::test]
async fn shutdown_stops_loop() {
    let fx = Fx::new().await;
    let handle = fx.start();
    tokio::time::timeout(Duration::from_secs(5), handle.shutdown())
        .await
        .expect("the loop stops");

    fx.add_source("trading/smc", "a", None);
    fx.assert_no_more("wiki_ingestor", 0, Duration::from_millis(300))
        .await;
}

#[tokio::test]
async fn all_mode_wiki_agents_hidden_from_task_create_enum() {
    use crate::services::task_flow::agent_settings::AGENT_SPECS;

    let wiki_agents = ["wiki_ingestor", "wiki_curator"];
    let fx = Fx::new().await;
    for id in wiki_agents {
        let spec = AGENT_SPECS.iter().find(|spec| spec.id == id).unwrap();
        assert_eq!(spec.mode, orchestrator::AgentMode::All, "{id}");
        assert_eq!(spec.parent_id, Some("wiki_root"), "{id}");
    }
    let offered = fx.orchestrator.tasks().available_agents();
    let names: Vec<_> = offered
        .iter()
        .map(|agent| agent.agent_id.as_str())
        .collect();
    assert!(
        wiki_agents.iter().all(|id| !names.contains(id)),
        "{names:?}"
    );
    let tools = orchestrator::task::tools::definitions(&offered);
    let create = serde_json::to_string(
        &tools
            .iter()
            .find(|t| t.name == "task_create")
            .unwrap()
            .parameters,
    )
    .unwrap();
    assert!(
        wiki_agents.iter().all(|id| !create.contains(id)),
        "{create}"
    );
}
