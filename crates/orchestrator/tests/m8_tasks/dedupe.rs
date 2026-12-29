use super::support::*;
use orchestrator::test_support::{FakeClock, ScriptedGateway};
use orchestrator::{
    ConfigReason, CreateTask, ErrorCode, Orchestrator, ScopeFilter, TaskFilter, TaskSource,
    TaskStatus,
};
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Connection, SqliteConnection};
use std::sync::Arc;
use std::time::Duration;

fn keyed(key: &str) -> CreateTask {
    let mut req = CreateTask::new("t", "go");
    req.dedupe_key = Some(key.into());
    req
}

#[tokio::test]
async fn dedupe_key_returns_existing_active_task() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.hold();
    gw.push_text("x");
    let o = env.build(&gw).await;
    let a = o.tasks().create(keyed("k")).await.unwrap();
    let b = o.tasks().create(keyed("k")).await.unwrap();
    assert_eq!(a.id, b.id);
    gw.release();
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn dedupe_key_allows_new_task_after_terminal() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_text("one");
    gw.push_text("two");
    let o = env.build(&gw).await;
    let a = o.tasks().create(keyed("k")).await.unwrap();
    wait_status(&o, &a.id, TaskStatus::Completed).await;
    let b = o.tasks().create(keyed("k")).await.unwrap();
    assert_ne!(a.id, b.id);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn concurrent_create_same_key_yields_one_task() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.hold();
    gw.push_text("x");
    let o = env.build(&gw).await;
    let tasks = o.tasks();
    let (a, b) = tokio::join!(tasks.create(keyed("k")), tasks.create(keyed("k")));
    assert_eq!(a.unwrap().id, b.unwrap().id);
    let page = tasks
        .list(&TaskFilter {
            dedupe_key: Some("k".into()),
            scope: ScopeFilter::Any,
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(page.items.len(), 1);
    gw.release();
    o.shutdown().await.unwrap();
}

async fn count(env: &Env, table: &str) -> i64 {
    let opts = SqliteConnectOptions::new()
        .filename(env.dir.path().join("store").join("orchestrator.db"))
        .busy_timeout(Duration::from_secs(5));
    let mut conn = SqliteConnection::connect_with(&opts).await.unwrap();
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}")))
        .fetch_one(&mut conn)
        .await
        .unwrap()
}

#[tokio::test]
async fn create_task_is_atomic_with_first_submit() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let o = env.build(&gw).await;
    o.fail_next_admission_before_commit();
    assert!(o.tasks().create(CreateTask::new("t", "go")).await.is_err());
    assert_eq!(count(&env, "tasks").await, 0);
    assert_eq!(count(&env, "sessions").await, 0);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn filter_counts_failed_by_dedupe_key() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_error(orchestrator::GatewayError::InvalidRequest);
    gw.push_text("ok");
    let o = env.build(&gw).await;
    let a = o.tasks().create(keyed("k")).await.unwrap();
    wait_status(&o, &a.id, TaskStatus::Failed).await;
    let b = o.tasks().create(keyed("k")).await.unwrap();
    wait_status(&o, &b.id, TaskStatus::Completed).await;
    let count = |status| TaskFilter {
        status: Some(status),
        dedupe_key: Some("k".into()),
        scope: ScopeFilter::Any,
        ..Default::default()
    };
    assert_eq!(
        o.tasks()
            .list(&count(TaskStatus::Failed))
            .await
            .unwrap()
            .items
            .len(),
        1
    );
    assert_eq!(
        o.tasks()
            .list(&count(TaskStatus::Completed))
            .await
            .unwrap()
            .items
            .len(),
        1
    );
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn all_mode_agent_can_be_task_root() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_text("x");
    let o = env.build(&gw).await;
    let mut req = CreateTask::new("t", "go");
    req.root_agent = Some("worker".into());
    assert_eq!(o.tasks().create(req).await.unwrap().agent_id, "worker");
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn subagent_mode_agent_cannot_be_task_root() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let o = env.build(&gw).await;
    let mut req = CreateTask::new("t", "go");
    req.root_agent = Some("sub".into());
    let err = o.tasks().create(req).await.unwrap_err();
    assert_eq!(err.code(), ErrorCode::InvalidInput);
    assert_eq!(count(&env, "tasks").await, 0);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn default_root_agent_must_be_primary() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    for (agent, ok) in [
        ("root", true),
        ("worker", false),
        ("sub", false),
        ("missing", false),
    ] {
        let mut config = env.config();
        config.default_root_agent = Some(agent.into());
        let built = Orchestrator::builder(config)
            .gateway(gw.clone())
            .agents(Env::agents())
            .build()
            .await;
        match built {
            Ok(o) => {
                assert!(ok, "{agent} must be rejected");
                o.shutdown().await.unwrap();
            }
            Err(err) => {
                assert!(!ok, "{agent} must be accepted: {err:?}");
                assert_eq!(err.reason(), Some(ConfigReason::InvalidDefaultRootAgent));
            }
        }
    }
}

#[tokio::test]
async fn available_agents_lists_only_primary() {
    let env = Env::new();
    let o = env.build(&ScriptedGateway::new()).await;
    let ids: Vec<_> = o
        .tasks()
        .available_agents()
        .into_iter()
        .map(|a| a.agent_id)
        .collect();
    assert_eq!(ids, vec!["root".to_owned()]);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn filter_by_source_and_active_only() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_text("a");
    let o = env.build(&gw).await;
    let mut req = CreateTask::new("t", "go");
    req.source = TaskSource::Autoflow;
    let t = o.tasks().create(req).await.unwrap();
    wait_status(&o, &t.id, TaskStatus::Completed).await;
    let f = |source, active_only| TaskFilter {
        source: Some(source),
        active_only,
        ..Default::default()
    };
    assert_eq!(
        o.tasks()
            .list(&f(TaskSource::Autoflow, false))
            .await
            .unwrap()
            .items
            .len(),
        1
    );
    assert_eq!(
        o.tasks()
            .list(&f(TaskSource::Voice, false))
            .await
            .unwrap()
            .items
            .len(),
        0
    );
    assert_eq!(
        o.tasks()
            .list(&f(TaskSource::Autoflow, true))
            .await
            .unwrap()
            .items
            .len(),
        0
    );
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn fake_clock_drives_created_at() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_text("a");
    let clock = Arc::new(FakeClock::new(
        chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap(),
    ));
    let o = Orchestrator::builder(env.config())
        .gateway(gw)
        .agents(Env::agents())
        .clock(clock.clone())
        .build()
        .await
        .unwrap();
    let t = o.tasks().create(CreateTask::new("t", "go")).await.unwrap();
    assert_eq!(t.created_at, 1_700_000_000_000);
    clock.advance(Duration::from_secs(60));
    let done = wait_status(&o, &t.id, TaskStatus::Completed).await;
    assert_eq!(done.finished_at, Some(1_700_000_060_000));
    o.shutdown().await.unwrap();
}
