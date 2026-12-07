use orchestrator::{ModelRole, TaskSource, TaskStatus};

use super::{Fx, text};

#[tokio::test]
async fn new_source_creates_one_ingest_task_with_dedupe_key() {
    let fx = Fx::new().await;
    let path = fx.add_source("trading/smc", "a", None);
    fx.script_ingest();
    let handle = fx.start();

    let tasks = fx.finished("wiki_ingestor", 1).await;
    assert_eq!(tasks.len(), 1);
    let task = &tasks[0];
    assert_eq!(task.source, TaskSource::Autoflow);
    assert_eq!(task.status, TaskStatus::Completed);
    assert_eq!(
        task.dedupe_key.as_deref(),
        Some("ingest:sources/trading/smc/a.md")
    );
    assert_eq!(task.references, [path]);
    handle.shutdown().await;
}

#[tokio::test]
async fn many_sources_run_one_task_at_a_time_in_path_order() {
    let fx = Fx::new().await;
    for stem in ["e", "c", "a", "d", "b"] {
        fx.write_source("trading/smc", stem, None);
        fx.script_ingest();
    }
    let handle = fx.start();

    let tasks = fx.finished("wiki_ingestor", 5).await;
    let keys: Vec<_> = tasks
        .iter()
        .map(|t| t.dedupe_key.clone().unwrap())
        .collect();
    let expected: Vec<_> = ["a", "b", "c", "d", "e"]
        .iter()
        .map(|stem| format!("ingest:sources/trading/smc/{stem}.md"))
        .collect();
    assert_eq!(keys, expected);
    for pair in tasks.windows(2) {
        let (earlier, later) = (&pair[0], &pair[1]);
        assert!(
            earlier.finished_at.unwrap() <= later.started_at.unwrap(),
            "Tasks overlapped: {earlier:?} / {later:?}"
        );
    }
    handle.shutdown().await;
}

#[tokio::test]
async fn ingest_prompt_lists_recent_same_topic_sources() {
    let fx = Fx::new().await;
    let older = fx.add_source("trading/smc", "older", None);
    let newer = fx.add_source("trading/smc", "newer", None);
    let elsewhere = fx.add_source("zzz/other", "old", None);
    for path in [&older, &newer, &elsewhere] {
        fx.summarize(path);
    }
    let target = fx.add_source("trading/smc", "target", None);
    fx.script_ingest();
    let handle = fx.start();
    fx.finished("wiki_ingestor", 1).await;

    let requests = fx.gateway.agent_requests();
    let prompt = requests
        .iter()
        .flat_map(|request| &request.messages)
        .find(|message| message.role == ModelRole::User)
        .unwrap()
        .text
        .clone();
    assert!(prompt.contains(&target), "{prompt}");
    assert!(prompt.contains("trading/smc/older.md"), "{prompt}");
    assert!(prompt.contains("trading/smc/newer.md"), "{prompt}");
    assert!(!prompt.contains("zzz/other"), "{prompt}");
    handle.shutdown().await;
}

#[tokio::test]
async fn a_partly_ingested_source_tells_the_agent_what_is_missing() {
    let fx = Fx::new().await;
    let path = fx.add_source("trading/smc", "one", None);
    fx.wiki
        .files()
        .write(
            "wiki/sources/trading/smc/one.md",
            "---\ntitle: One\ncategory: source_summary\n---\n\nSee [[concepts/order-flow]].\n",
            None,
        )
        .unwrap();
    fx.gateway.push_response(text("INGESTED"));
    let handle = fx.start();
    fx.finished("wiki_ingestor", 1).await;

    let prompt = fx.gateway.agent_requests()[0]
        .messages
        .iter()
        .find(|m| m.role == ModelRole::User)
        .unwrap()
        .text
        .clone();
    assert!(prompt.contains(&path), "{prompt}");
    assert!(prompt.contains("concepts/order-flow"), "{prompt}");
    handle.shutdown().await;
}
