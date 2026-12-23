use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex as AsyncMutex, Notify};
use tokio_util::sync::CancellationToken;

mod article_detail;
mod prefetch;

use crate::ports::Llm;
use crate::{
    ArticlePage, ArticleQuery, FeedItem, NewSource, NewsConfig, NewsError, NewsSource, NewsTopic,
    PageSource, SourcePatch, TopicInput, TopicPatch, address,
    clock::{Clock, SystemClock},
    collect,
    feed::FeedClient,
    image, schedule,
    store::{Headlines, RunStats, RunSummary, Store},
};

#[derive(Clone)]
pub struct Ports {
    pub pages: Arc<dyn PageSource>,
    pub llm: Option<Arc<dyn Llm>>,
}

impl std::fmt::Debug for Ports {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Ports")
            .field("pages", &"configured")
            .field("llm", &self.llm.is_some())
            .finish()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewsSettings {
    pub refresh_times: Vec<String>,
    pub timezone: String,
    pub target_language: String,
    pub llm_enabled: bool,
    /// Host-defined LLM provider key; empty means the host's default.
    #[serde(default)]
    pub llm_provider: String,
    /// Days an article is kept after it was discovered: 1 to 7, or the default 90.
    pub retention_days: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NewsSettingsPatch {
    pub refresh_times: Option<Vec<String>>,
    pub timezone: Option<String>,
    pub target_language: Option<String>,
    pub llm_enabled: Option<bool>,
    pub llm_provider: Option<String>,
    pub retention_days: Option<u32>,
}

#[derive(Clone)]
pub struct News {
    inner: Arc<NewsInner>,
}

struct NewsInner {
    config: NewsConfig,
    ports: Ports,
    store: Store,
    clock: Arc<dyn Clock>,
    feed_client: FeedClient,
    refresh_notify: Notify,
    settings_notify: Notify,
    prefetch_notify: Notify,
    refresh_state: Mutex<RefreshState>,
    article_locks: Mutex<HashMap<i64, Weak<AsyncMutex<()>>>>,
}

#[derive(Default)]
struct RefreshState {
    running: bool,
    pending: bool,
    active_run_id: Option<i64>,
}

impl News {
    pub fn open(config: NewsConfig, ports: Ports) -> Result<Self, NewsError> {
        Self::open_with_clock(config, ports, Arc::new(SystemClock))
    }

    pub(crate) fn open_with_clock(
        config: NewsConfig,
        ports: Ports,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, NewsError> {
        let feed_client = FeedClient::new(&config.user_agent, config.allow_private_hosts)?;
        let store = Store::open(&config.db_path, clock.now_unix_seconds())?;
        Ok(Self {
            inner: Arc::new(NewsInner {
                config,
                ports,
                store,
                clock,
                feed_client,
                refresh_notify: Notify::new(),
                settings_notify: Notify::new(),
                prefetch_notify: Notify::new(),
                refresh_state: Mutex::new(RefreshState::default()),
                article_locks: Mutex::new(HashMap::new()),
            }),
        })
    }

    pub fn sources(&self) -> Sources<'_> {
        Sources { news: self }
    }

    pub fn topics(&self) -> Topics<'_> {
        Topics { news: self }
    }

    pub fn settings(&self) -> Result<NewsSettings, NewsError> {
        self.inner.store.settings()
    }

    pub fn update_settings(&self, patch: NewsSettingsPatch) -> Result<NewsSettings, NewsError> {
        let previous = self.inner.store.settings()?;
        let settings = self.inner.store.update_settings(patch)?;
        if settings.retention_days != previous.retention_days {
            self.inner.store.prune(self.now())?;
        }
        self.inner.settings_notify.notify_one();
        self.inner.prefetch_notify.notify_one();
        Ok(settings)
    }

    pub fn articles(&self, query: &ArticleQuery) -> Result<ArticlePage, NewsError> {
        let settings = self.settings()?;
        self.inner.store.articles(query, &settings.target_language)
    }

    /// The newest articles of each topic, short enough for a Device screen.
    pub fn headlines(&self) -> Result<Headlines, NewsError> {
        self.inner
            .store
            .headlines(&self.settings()?.target_language)
    }

    /// The article's photo as [`crate::PHOTO_WIDTH`] × [`crate::PHOTO_HEIGHT`] pixels of blue,
    /// green, red bytes. `None` when the article has no photo wide enough.
    pub async fn article_photo(&self, id: i64) -> Result<Option<Vec<u8>>, NewsError> {
        let Some(url) = self.inner.store.image_url(id)? else {
            return Ok(None);
        };
        let bytes = self.inner.feed_client.fetch_bytes(&url).await?;
        tokio::task::spawn_blocking(move || image::crop(bytes))
            .await
            .map_err(|_| NewsError::Feed("image could not be decoded".into()))?
    }

    pub fn latest_run(&self) -> Result<Option<RunSummary>, NewsError> {
        self.inner.store.latest_run()
    }

    /// Requests a run and returns immediately. Multiple calls during one run coalesce.
    pub fn refresh(&self) {
        let _ = self.request_refresh();
    }

    /// Requests a run and returns its ID when it has already started.
    /// A `None` result means the scheduler will create the run asynchronously.
    pub fn request_refresh(&self) -> Option<i64> {
        let mut state = self
            .inner
            .refresh_state
            .lock()
            .expect("news refresh state lock poisoned");
        let active_run_id = if state.running {
            state.active_run_id
        } else {
            state.pending = true;
            None
        };
        drop(state);
        self.inner.refresh_notify.notify_one();
        active_run_id
    }

    /// Runs the collection loop, and fetches article content after each run, until the caller
    /// cancels it.
    pub async fn run_schedule(self, cancellation: CancellationToken) {
        tokio::join!(
            self.collection_loop(&cancellation),
            self.prefetch_loop(&cancellation)
        );
    }

    async fn collection_loop(&self, cancellation: &CancellationToken) {
        loop {
            if cancellation.is_cancelled() {
                break;
            }
            let delay = match self
                .settings()
                .and_then(|settings| schedule::next_run_at(self.now(), &settings))
            {
                Ok(next) => Duration::from_secs(next.saturating_sub(self.now()) as u64),
                Err(error) => {
                    tracing::warn!(%error, "news schedule settings invalid; retrying in 60s");
                    Duration::from_secs(60)
                }
            };
            tokio::select! {
                _ = cancellation.cancelled() => break,
                _ = self.inner.settings_notify.notified() => {}
                _ = self.inner.refresh_notify.notified() => {
                    if self.take_manual_refresh() {
                        self.run_collection("manual", cancellation).await;
                    }
                }
                _ = tokio::time::sleep(delay) => {
                    self.run_collection("schedule", cancellation).await;
                }
            }
        }
    }

    pub(crate) fn now(&self) -> i64 {
        self.inner.clock.now_unix_seconds()
    }

    pub(crate) fn store(&self) -> &Store {
        &self.inner.store
    }

    pub(crate) fn feed_client(&self) -> &FeedClient {
        &self.inner.feed_client
    }

    pub(crate) fn ports(&self) -> &Ports {
        &self.inner.ports
    }

    pub(crate) fn article_lock(&self, id: i64) -> Arc<AsyncMutex<()>> {
        let mut locks = self
            .inner
            .article_locks
            .lock()
            .expect("news article lock registry poisoned");
        locks.retain(|_, lock| lock.strong_count() > 0);
        if let Some(lock) = locks.get(&id).and_then(Weak::upgrade) {
            return lock;
        }
        let lock = Arc::new(AsyncMutex::new(()));
        locks.insert(id, Arc::downgrade(&lock));
        lock
    }

    async fn run_collection(&self, trigger: &str, cancellation: &CancellationToken) {
        let run_id = {
            let mut state = self
                .inner
                .refresh_state
                .lock()
                .expect("news refresh state lock poisoned");
            state.running = true;
            state.pending = false;
            state.active_run_id = None;
            match self.inner.store.begin_run(trigger, self.now()) {
                Ok(id) => {
                    state.active_run_id = Some(id);
                    id
                }
                Err(_) => {
                    state.running = false;
                    state.pending = false;
                    state.active_run_id = None;
                    return;
                }
            }
        };
        let mut stats = RunStats::default();
        let completed = match collect::collect(self, cancellation, &mut stats).await {
            Ok(completed) => completed,
            Err(error) => {
                stats.errors.push(error.to_string());
                false
            }
        };
        let status = if completed { "done" } else { "aborted" };
        // A refresh received while this run was active belongs to this run.
        let mut state = self
            .inner
            .refresh_state
            .lock()
            .expect("news refresh state lock poisoned");
        let _ = self
            .inner
            .store
            .finish_run(run_id, status, self.now(), &stats);
        state.running = false;
        state.pending = false;
        state.active_run_id = None;
        drop(state);
        self.inner.prefetch_notify.notify_one();
    }

    fn take_manual_refresh(&self) -> bool {
        let mut state = self
            .inner
            .refresh_state
            .lock()
            .expect("news refresh state lock poisoned");
        if state.pending {
            state.pending = false;
            true
        } else {
            false
        }
    }
}

pub struct Sources<'a> {
    news: &'a News,
}

impl Sources<'_> {
    pub fn list(&self) -> Result<Vec<NewsSource>, NewsError> {
        self.news.inner.store.sources()
    }

    pub async fn add(&self, mut input: NewSource) -> Result<NewsSource, NewsError> {
        input.rss_url =
            address::checked_http_url(&input.rss_url, self.news.inner.config.allow_private_hosts)
                .await?;
        self.news.inner.store.add_source(input, self.news.now())
    }

    pub async fn update(&self, id: i64, mut patch: SourcePatch) -> Result<NewsSource, NewsError> {
        if let Some(url) = patch.rss_url.take() {
            patch.rss_url = Some(
                address::checked_http_url(&url, self.news.inner.config.allow_private_hosts).await?,
            );
        }
        self.news.inner.store.update_source(id, patch)
    }

    pub async fn test_feed(&self, url: &str) -> Result<Vec<FeedItem>, NewsError> {
        self.news.inner.feed_client.fetch(url).await
    }

    pub fn remove(&self, id: i64) -> Result<(), NewsError> {
        self.news.inner.store.remove_source(id)
    }
}

pub struct Topics<'a> {
    news: &'a News,
}

impl Topics<'_> {
    pub fn list(&self) -> Result<Vec<NewsTopic>, NewsError> {
        self.news.inner.store.topics()
    }

    pub fn add(&self, input: TopicInput) -> Result<NewsTopic, NewsError> {
        self.news.inner.store.add_topic(input)
    }

    pub fn update(&self, id: i64, patch: TopicPatch) -> Result<NewsTopic, NewsError> {
        self.news.inner.store.update_topic(id, patch)
    }

    pub fn remove(&self, id: i64) -> Result<(), NewsError> {
        self.news.inner.store.remove_topic(id)
    }
}
