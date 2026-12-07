use super::support::*;
use orchestrator::test_support::ScriptedGateway;
use orchestrator::{CreateTask, ScopeFilter, TaskFilter, TaskScope, TaskStatus};

#[tokio::test]
async fn admin_sees_all_scopes_and_scoped_callers_only_their_own() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    for t in ["a", "b", "c"] {
        gw.push_text(t);
    }
    let o = env.build(&gw).await;
    let mut sub_all = o.tasks().subscribe_all();
    let admin = o
        .tasks()
        .create(CreateTask::new("System audit", "audit"))
        .await
        .unwrap();
    let mut r1 = CreateTask::new("Living room", "weather forecast");
    r1.scope = TaskScope::new("device:1", "agent:10");
    let d1 = o.tasks().create(r1).await.unwrap();
    let mut r2 = CreateTask::new("Bedroom", "alarm");
    r2.scope = TaskScope::new("device:2", "agent:10");
    let d2 = o.tasks().create(r2).await.unwrap();
    for id in [&admin.id, &d1.id, &d2.id] {
        wait_status(&o, id, TaskStatus::Completed).await;
    }
    let mut seen = 0;
    while seen < 3 {
        if let Some(orchestrator::FeedItem::Task(orchestrator::TaskEvent::Terminal { .. })) =
            sub_all.recv().await
        {
            seen += 1;
        }
    }

    let all = TaskFilter {
        scope: ScopeFilter::Any,
        ..Default::default()
    };
    assert_eq!(o.tasks().list(&all).await.unwrap().items.len(), 3);
    let search = TaskFilter {
        query: Some("weather".into()),
        ..all.clone()
    };
    let hits = o.tasks().list(&search).await.unwrap().items;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, d1.id);

    let dev1 = ScopeFilter::Of(TaskScope::new("device:1", "agent:10"));
    assert!(o.tasks().get(&d1.id, &dev1).await.is_ok());
    assert!(o.tasks().get(&d2.id, &dev1).await.is_err());
    let own = TaskFilter {
        scope: dev1.clone(),
        ..Default::default()
    };
    assert_eq!(o.tasks().list(&own).await.unwrap().items.len(), 1);

    o.tasks().delete(&d1.id, &ScopeFilter::Any).await.unwrap();
    assert_eq!(o.tasks().list(&all).await.unwrap().items.len(), 2);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn pagination_follows_cursor() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    for _ in 0..3 {
        gw.push_text("x");
    }
    let o = env.build(&gw).await;
    for i in 0..3 {
        let t = o
            .tasks()
            .create(CreateTask::new(format!("t{i}"), "go"))
            .await
            .unwrap();
        wait_status(&o, &t.id, TaskStatus::Completed).await;
    }
    let mut filter = TaskFilter {
        limit: Some(2),
        ..Default::default()
    };
    let first = o.tasks().list(&filter).await.unwrap();
    assert_eq!(first.items.len(), 2);
    filter.cursor = first.next_cursor;
    let second = o.tasks().list(&filter).await.unwrap();
    assert_eq!(second.items.len(), 1);
    assert!(second.next_cursor.is_none());

    let numbered = TaskFilter {
        limit: Some(2),
        offset: Some(2),
        ..Default::default()
    };
    let page_two = o.tasks().list(&numbered).await.unwrap();
    assert_eq!(page_two.items.len(), 1);
    assert_eq!(page_two.items[0].id, second.items[0].id);
    assert_eq!(o.tasks().count(&numbered).await.unwrap(), 3);
    let none = TaskFilter {
        query: Some("no such task".into()),
        ..Default::default()
    };
    assert_eq!(o.tasks().count(&none).await.unwrap(), 0);
    o.shutdown().await.unwrap();
}
