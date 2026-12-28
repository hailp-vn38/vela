//! The auto-flow loop on a real `Orchestrator` with a scripted model, a vault in a temp
//! directory and a ledger in a temp SQLite database.

mod ingest;
mod queue;
mod review;
mod synthesis;
mod waiting;

use std::sync::Arc;
use std::time::Duration;

use ::wiki::{Wiki, WikiConfig, WriteTopicSource};
use orchestrator::{
    AgentDefinition, AgentMode, Orchestrator, OrchestratorConfig, ScopeFilter, Task, TaskFilter,
    test_support::{FakeClock, ScriptedGateway},
};
use tokio::sync::Notify;

use super::ledger::CollectionLedger;
use super::review::{REVIEWER_AGENT, WikiReviewSubmitTool};
use super::{AutoFlow, AutoFlowHandle, Shared};
use crate::{
    config::DatabaseConfig,
    database::{Database, wiki_reviews::WikiReviews},
};

pub(super) struct Fx {
    pub _dir: tempfile::TempDir,
    pub orchestrator: Arc<Orchestrator>,
    pub gateway: Arc<ScriptedGateway>,
    pub wiki: Wiki,
    pub ledger: CollectionLedger,
    pub reviews: WikiReviews,
    pub database: Database,
    pub shared: Arc<Shared>,
    pub notify: Arc<Notify>,
    pub vault: std::path::PathBuf,
}

impl Fx {
    pub(super) async fn new() -> Self {
        Self::build(None, false).await
    }

    /// Like `paused`, with the orchestrator on `clock` and one automatic resume per turn, so a
    /// retryable provider error runs out of attempts after two tries.
    pub(super) async fn paused_retrying(clock: Arc<FakeClock>) -> Self {
        let fx = Self::build(Some(clock), false).await;
        tokio::time::pause();
        fx
    }

    /// Like `new`, with `wiki_reviewer` switched on.
    pub(super) async fn reviewed() -> Self {
        Self::build(None, true).await
    }

    async fn build(clock: Option<Arc<FakeClock>>, reviewed: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("vault");
        let wiki = Wiki::builder(WikiConfig::new(&vault)).open().unwrap();
        let database = Database::connect(&DatabaseConfig {
            url: format!("sqlite://{}", dir.path().join("voice-agent.db").display()),
            ..DatabaseConfig::default()
        })
        .await
        .unwrap();
        let ledger = CollectionLedger::new(database.pool().clone());
        let reviews = WikiReviews::new(database.pool().clone());
        let gateway = ScriptedGateway::new();
        let mut config = OrchestratorConfig::new(dir.path().join("orch"));
        config.default_root_agent = Some("daily_root".to_owned());
        if clock.is_some() {
            config.runtime.max_resume_attempts = 1;
        }
        // A slow reply must not trip the request limit: some tests keep a Task running for hours.
        let agent = |id: &str, mode| {
            let mut agent = AgentDefinition::new(id, "fake", "test-model")
                .with_mode(mode)
                .with_instructions("test");
            agent.limits = orchestrator::RequestLimits::uniform(Duration::from_secs(24 * 3600));
            agent
        };
        let mut agents = vec![
            agent("daily_root", AgentMode::Primary),
            agent("source_collector", AgentMode::Primary),
            agent("wiki_root", AgentMode::Primary),
            agent("wiki_ingestor", AgentMode::All),
            agent("wiki_curator", AgentMode::All),
        ];
        if reviewed {
            agents.push(
                agent(REVIEWER_AGENT, AgentMode::All).with_allowed_tools(["wiki_review_submit"]),
            );
        }
        let submit = WikiReviewSubmitTool::new(wiki.clone(), reviews.clone());
        let mut builder = Orchestrator::builder(config)
            .gateway(gateway.clone())
            .host_tools(vec![Arc::new(submit) as Arc<dyn orchestrator::HostTool>]);
        if let Some(clock) = clock {
            builder = builder.clock(clock);
        }
        let orchestrator = Arc::new(builder.agents(agents).build().await.unwrap());
        let notify = Arc::new(Notify::new());
        Self {
            _dir: dir,
            orchestrator,
            gateway,
            wiki,
            ledger,
            reviews,
            database,
            shared: Shared::new(Arc::clone(&notify)),
            notify,
            vault,
        }
    }

    /// Like `new`, with the clock stopped: the loop's waits (settle, retry delay, hours of a
    /// manual Task) pass as the test sleeps. Opened first, because the pool times out when the
    /// clock jumps while it connects.
    pub(super) async fn paused() -> Self {
        let fx = Self::new().await;
        tokio::time::pause();
        fx
    }

    pub(super) fn flow(&self) -> AutoFlow {
        AutoFlow {
            orchestrator: Arc::clone(&self.orchestrator),
            wiki: self.wiki.clone(),
            ledger: self.ledger.clone(),
            reviews: self.reviews.clone(),
            shared: Arc::clone(&self.shared),
            vault_dir: self.vault.clone(),
            watch_sources: false,
        }
    }

    pub(super) fn start(&self) -> AutoFlowHandle {
        self.flow().spawn()
    }

    /// Writes `sources/<topic>/<stem>.md` (with an optional `video_id`) and wakes the loop.
    pub(super) fn add_source(&self, topic: &str, stem: &str, video_id: Option<&str>) -> String {
        self.write_source(topic, stem, video_id);
        self.notify.notify_one();
        format!("sources/{topic}/{stem}.md")
    }

    pub(super) fn write_source(&self, topic: &str, stem: &str, video_id: Option<&str>) {
        self.wiki
            .files()
            .write_topic_source(WriteTopicSource {
                topic_folder: topic.to_owned(),
                file_stem: Some(stem.to_owned()),
                title: format!("Source {stem}"),
                raw_body: format!("Transcript of {stem} with enough words."),
                body_heading: None,
                tags: vec![],
                extra_frontmatter: video_id
                    .map(|id| vec![("video_id".to_owned(), serde_json::json!(id))])
                    .unwrap_or_default(),
                header_bullets: vec![],
                preview_chars: None,
            })
            .unwrap();
    }

    /// The summary page that makes `path` ingested.
    pub(super) fn summarize(&self, path: &str) {
        summarize(&self.wiki, path);
    }

    /// The next model call ingests the source its prompt names, as a working `wiki_ingestor` would.
    pub(super) fn script_ingest(&self) {
        let wiki = self.wiki.clone();
        let source = regex::Regex::new(r"sources/[^`\s]+\.md").unwrap();
        self.gateway.push_with(move |request| {
            let prompt = &request.messages[0].text;
            if let Some(path) = source.find(prompt) {
                summarize(&wiki, path.as_str());
            }
            text("INGESTED")
        });
    }

    pub(super) fn script_failure(&self, code: &'static str) {
        self.gateway
            .push_error(orchestrator::GatewayError::HostPermanent {
                code,
                message: "scripted failure",
            });
    }

    /// Every Task, oldest first.
    pub(super) async fn tasks(&self) -> Vec<Task> {
        let mut tasks = Vec::new();
        let mut filter = TaskFilter {
            scope: ScopeFilter::Any,
            ..Default::default()
        };
        loop {
            let page = self.orchestrator.tasks().list(&filter).await.unwrap();
            tasks.extend(page.items);
            match page.next_cursor {
                Some(cursor) => filter.cursor = Some(cursor),
                None => break,
            }
        }
        tasks.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
        tasks
    }

    pub(super) async fn tasks_of(&self, agent: &str) -> Vec<Task> {
        self.tasks()
            .await
            .into_iter()
            .filter(|task| task.agent_id == agent)
            .collect()
    }

    /// Waits (in real time, so a stopped clock stays stopped) until `count` Tasks of `agent` are
    /// finished.
    pub(super) async fn finished(&self, agent: &str, count: usize) -> Vec<Task> {
        for _ in 0..300 {
            let tasks = self.tasks_of(agent).await;
            if tasks.len() >= count && tasks.iter().all(|t| t.status.is_terminal()) {
                return tasks;
            }
            spin(Duration::from_millis(20)).await;
        }
        panic!(
            "expected {count} finished {agent} Tasks, have {:?}",
            self.tasks_of(agent)
                .await
                .iter()
                .map(|t| (&t.title, t.status))
                .collect::<Vec<_>>()
        );
    }

    /// Lets the loop run on for `wait` of real time, then checks it created no further Task of
    /// `agent`.
    pub(super) async fn assert_no_more(&self, agent: &str, count: usize, wait: Duration) {
        spin(wait).await;
        assert_eq!(self.tasks_of(agent).await.len(), count);
    }

    /// Moves a stopped clock forward in steps, letting the loop run between them.
    pub(super) async fn elapse(&self, total: Duration) {
        let step = Duration::from_secs(30);
        let mut left = total;
        while !left.is_zero() {
            let now = left.min(step);
            tokio::time::advance(now).await;
            spin(Duration::from_millis(10)).await;
            left -= now;
        }
        spin(Duration::from_millis(100)).await;
    }

    pub(super) async fn assert_count(&self, agent: &str, count: usize) {
        assert_eq!(self.tasks_of(agent).await.len(), count);
    }
}

/// Waits `wait` of real time while keeping the runtime busy: a stopped clock only moves when the
/// runtime is idle, and it must not jump while the database is still answering.
pub(super) async fn spin(wait: Duration) {
    let until = std::time::Instant::now() + wait;
    while std::time::Instant::now() < until {
        tokio::task::yield_now().await;
        std::thread::sleep(Duration::from_millis(1));
    }
}

pub(super) fn text(text: &str) -> orchestrator::ModelResponse {
    orchestrator::ModelResponse {
        text: text.to_owned(),
        finish_reason: "end_turn".to_owned(),
        tool_calls: Vec::new(),
        usage: None,
    }
}

pub(super) fn summarize(wiki: &Wiki, path: &str) {
    let scoped = path.trim_start_matches("sources/");
    wiki.files()
        .write(
            &format!("wiki/sources/{scoped}"),
            "---\ntitle: Summary\ncategory: source_summary\n---\n\nSummary.\n",
            None,
        )
        .unwrap();
}
