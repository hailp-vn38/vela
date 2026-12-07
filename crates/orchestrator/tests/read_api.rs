//! Read API (scripted gateway + real SQLite): `sessions().{list, search, get, list_runs, get_run,
//! list_turns, search_history}`. Deterministic fake gateway, not live-provider evidence.
use orchestrator::test_support::ScriptedGateway;
use orchestrator::{
    AgentDefinition, AgentMode, CallerContext, ErrorCode, HistorySearch, MessageRole, Orchestrator,
    OrchestratorConfig, PageRequest, RunStatus, SessionFilter, SessionSearch,
};
use std::sync::Arc;
use std::time::Duration;

struct Env {
    dir: tempfile::TempDir,
}

impl Env {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    async fn build(&self, gw: &Arc<ScriptedGateway>) -> Orchestrator {
        let mut cfg = OrchestratorConfig::new(self.dir.path().join("store"));
        cfg.runtime.page_size = 2;
        Orchestrator::builder(cfg)
            .gateway(gw.clone())
            .agents(vec![
                AgentDefinition::new("root", "fake", "model-x")
                    .with_mode(AgentMode::Primary)
                    .with_instructions("You are the root test agent."),
                AgentDefinition::new("other", "fake", "model-x")
                    .with_mode(AgentMode::Primary)
                    .with_instructions("You are the other agent."),
            ])
            .build()
            .await
            .unwrap()
    }
}

fn alice() -> CallerContext {
    CallerContext::new("alice", "ws1")
}

fn bob() -> CallerContext {
    CallerContext::new("bob", "ws1")
}

async fn run_turn(o: &Orchestrator, c: &CallerContext, session: &str, text: &str) -> String {
    let turn = o.sessions().submit(c, session, text).await.unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let r = o
            .sessions()
            .result(c, session, &turn.turn_id)
            .await
            .unwrap();
        if r.status != RunStatus::Running {
            return turn.turn_id;
        }
        assert!(tokio::time::Instant::now() < deadline, "run stuck");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn sessions_list_filter_search_and_get() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let o = env.build(&gw).await;

    let s1 = o.sessions().create(&alice(), "root").await.unwrap();
    let s2 = o.sessions().create(&alice(), "other").await.unwrap();
    let s3 = o.sessions().create(&alice(), "root").await.unwrap();
    let foreign = o.sessions().create(&bob(), "root").await.unwrap();
    gw.push_text("banana answer");
    run_turn(&o, &alice(), &s1, "tell me about 100%_fruit").await;
    o.sessions().archive(&alice(), &s3).await.unwrap();

    // Newest first, scoped to caller, paged by page_size = 2.
    let p1 = o
        .sessions()
        .list(&alice(), &SessionFilter::default(), PageRequest::first(10))
        .await
        .unwrap();
    let ids: Vec<_> = p1.items.iter().map(|s| s.session_id.as_str()).collect();
    assert_eq!(ids, [s3.as_str(), s2.as_str()]);
    let p2 = o
        .sessions()
        .list(
            &alice(),
            &SessionFilter::default(),
            PageRequest::after(p1.next_cursor.unwrap(), 10),
        )
        .await
        .unwrap();
    assert_eq!(p2.items.len(), 1);
    assert_eq!(p2.items[0].session_id, s1);
    assert!(p2.next_cursor.is_none());
    assert!(!ids.contains(&foreign.as_str()));

    let archived = o
        .sessions()
        .list(
            &alice(),
            &SessionFilter {
                archived: Some(true),
                ..Default::default()
            },
            PageRequest::first(10),
        )
        .await
        .unwrap();
    assert_eq!(archived.items.len(), 1);
    assert!(archived.items[0].archived);

    let by_agent = o
        .sessions()
        .list(
            &alice(),
            &SessionFilter {
                agent_id: Some("other".into()),
                ..Default::default()
            },
            PageRequest::first(10),
        )
        .await
        .unwrap();
    assert_eq!(by_agent.items.len(), 1);
    assert_eq!(by_agent.items[0].session_id, s2);

    // Search content; LIKE wildcards in the keyword are literal.
    let hit = o
        .sessions()
        .search(
            &alice(),
            &SessionSearch::new("BANANA"),
            PageRequest::first(10),
        )
        .await
        .unwrap();
    assert_eq!(hit.items.len(), 1);
    assert_eq!(hit.items[0].session_id, s1);
    let literal = o
        .sessions()
        .search(
            &alice(),
            &SessionSearch::new("100%_f"),
            PageRequest::first(10),
        )
        .await
        .unwrap();
    assert_eq!(literal.items.len(), 1);
    let wildcard_only = o
        .sessions()
        .search(&alice(), &SessionSearch::new("%"), PageRequest::first(10))
        .await
        .unwrap();
    assert_eq!(
        wildcard_only.items.len(),
        1,
        "only the message with a literal %"
    );
    assert!(
        o.sessions()
            .search(
                &bob(),
                &SessionSearch::new("banana"),
                PageRequest::first(10)
            )
            .await
            .unwrap()
            .items
            .is_empty()
    );
    let empty = o
        .sessions()
        .search(&alice(), &SessionSearch::new("  "), PageRequest::first(10))
        .await
        .unwrap_err();
    assert_eq!(empty.code(), ErrorCode::InvalidInput);

    let got = o.sessions().get(&alice(), &s1).await.unwrap();
    assert_eq!(got.agent_id, "root");
    assert!(got.parent_session_id.is_none() && !got.archived);
    assert_eq!(
        o.sessions()
            .get(&alice(), &foreign)
            .await
            .unwrap_err()
            .code(),
        ErrorCode::PermissionDenied
    );
    assert_eq!(
        o.sessions().get(&alice(), "nope").await.unwrap_err().code(),
        ErrorCode::NotFound
    );
}

#[tokio::test]
async fn runs_turns_and_history_search() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let o = env.build(&gw).await;

    let s1 = o.sessions().create(&alice(), "root").await.unwrap();
    let s2 = o.sessions().create(&alice(), "root").await.unwrap();
    gw.push_text("first reply about apples");
    let t1 = run_turn(&o, &alice(), &s1, "question one").await;
    gw.push_text("second reply");
    let t2 = run_turn(&o, &alice(), &s1, "question two about Apples").await;
    gw.push_text("other session apples");
    run_turn(&o, &alice(), &s2, "hello").await;

    // Turns: creation order, input + output, paged (page_size = 2).
    let turns = o
        .sessions()
        .list_turns(&alice(), &s1, PageRequest::first(10))
        .await
        .unwrap();
    assert_eq!(turns.items.len(), 2);
    assert_eq!(turns.items[0].turn_id, t1);
    assert_eq!(turns.items[0].input.as_deref(), Some("question one"));
    assert_eq!(
        turns.items[0].output.as_deref(),
        Some("first reply about apples")
    );
    assert_eq!(turns.items[0].attempts, 1);
    assert_eq!(turns.items[1].turn_id, t2);
    assert!(turns.next_cursor.is_none());
    let first = o
        .sessions()
        .list_turns(&alice(), &s1, PageRequest::first(1))
        .await
        .unwrap();
    assert_eq!(first.items.len(), 1);
    let second = o
        .sessions()
        .list_turns(
            &alice(),
            &s1,
            PageRequest::after(first.next_cursor.unwrap(), 1),
        )
        .await
        .unwrap();
    assert_eq!(second.items[0].turn_id, t2);
    assert!(
        o.sessions()
            .list_turns(&bob(), &s1, PageRequest::first(1))
            .await
            .is_err()
    );

    // Cursor of one query is rejected by another.
    let runs_cursor = o
        .sessions()
        .list_runs(&alice(), &s1, None, PageRequest::first(1))
        .await
        .unwrap()
        .next_cursor
        .unwrap();
    assert_eq!(
        o.sessions()
            .list_turns(&alice(), &s1, PageRequest::after(runs_cursor, 1))
            .await
            .unwrap_err()
            .code(),
        ErrorCode::InvalidInput
    );

    // Runs + get_run.
    let runs = o
        .sessions()
        .list_runs(&alice(), &s1, None, PageRequest::first(10))
        .await
        .unwrap();
    assert_eq!(runs.items.len(), 2);
    assert!(
        runs.items
            .iter()
            .all(|r| r.status == RunStatus::Completed && r.attempt == 0)
    );
    let only_t2 = o
        .sessions()
        .list_runs(&alice(), &s1, Some(&t2), PageRequest::first(10))
        .await
        .unwrap();
    assert_eq!(only_t2.items.len(), 1);
    assert_eq!(only_t2.items[0].turn_id, t2);
    let run = o
        .sessions()
        .get_run(&alice(), &only_t2.items[0].run_id)
        .await
        .unwrap();
    assert_eq!(run, only_t2.items[0]);
    assert_eq!(
        o.sessions()
            .get_run(&bob(), &run.run_id)
            .await
            .unwrap_err()
            .code(),
        ErrorCode::PermissionDenied
    );
    assert_eq!(
        o.sessions()
            .get_run(&alice(), "nope")
            .await
            .unwrap_err()
            .code(),
        ErrorCode::NotFound
    );

    // History search across sessions, newest first, with filters.
    let hits = o
        .sessions()
        .search_history(
            &alice(),
            &HistorySearch::new("apples"),
            PageRequest::first(10),
        )
        .await
        .unwrap();
    assert_eq!(hits.items.len(), 2);
    let all = {
        let mut out = Vec::new();
        let mut cursor = None;
        loop {
            let page = o
                .sessions()
                .search_history(
                    &alice(),
                    &HistorySearch::new("apples"),
                    PageRequest {
                        cursor: cursor.clone(),
                        limit: 10,
                    },
                )
                .await
                .unwrap();
            out.extend(page.items);
            match page.next_cursor {
                Some(c) => cursor = Some(c),
                None => break out,
            }
        }
    };
    assert_eq!(all.len(), 3);
    assert_eq!(all[0].session_id, s2, "newest first");
    assert!(all.iter().all(|h| h.root_session_id == h.session_id));
    assert!(
        all.iter()
            .all(|h| h.snippet.to_lowercase().contains("apples"))
    );

    let only_s1_user = o
        .sessions()
        .search_history(
            &alice(),
            &HistorySearch {
                text: "apples".into(),
                root_session_id: Some(s1.clone()),
                role: Some(MessageRole::User),
            },
            PageRequest::first(10),
        )
        .await
        .unwrap();
    assert_eq!(only_s1_user.items.len(), 1);
    assert_eq!(
        only_s1_user.items[0].message.text,
        "question two about Apples"
    );

    assert!(
        o.sessions()
            .search_history(
                &bob(),
                &HistorySearch::new("apples"),
                PageRequest::first(10)
            )
            .await
            .unwrap()
            .items
            .is_empty()
    );
    assert!(
        o.sessions()
            .search_history(
                &bob(),
                &HistorySearch {
                    root_session_id: Some(s1),
                    ..HistorySearch::new("apples")
                },
                PageRequest::first(10)
            )
            .await
            .is_err()
    );
}
