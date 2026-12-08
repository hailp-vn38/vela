use std::sync::{
    Arc, Mutex,
    atomic::{AtomicI64, Ordering},
};

use async_trait::async_trait;

use crate::{
    Llm, LlmError, LoadedPage, News, NewsConfig, NewsError, PageError, PageSource, Ports,
    clock::Clock, store::ArticleInsert,
};

#[derive(Default, Clone)]
pub struct FakePages {
    state: Arc<Mutex<FakePagesState>>,
}

#[derive(Default)]
struct FakePagesState {
    pages: Vec<(String, Result<String, PageError>)>,
    opened: Vec<String>,
}

impl FakePages {
    pub fn with_markdown(url: impl Into<String>, markdown: impl Into<String>) -> Self {
        let pages = Self::default();
        pages.add_markdown(url, markdown);
        pages
    }

    pub fn add_markdown(&self, url: impl Into<String>, markdown: impl Into<String>) {
        self.state
            .lock()
            .expect("fake pages lock poisoned")
            .pages
            .push((url.into(), Ok(markdown.into())));
    }

    pub fn add_error(&self, url: impl Into<String>, error: PageError) {
        self.state
            .lock()
            .expect("fake pages lock poisoned")
            .pages
            .push((url.into(), Err(error)));
    }

    pub fn opened_urls(&self) -> Vec<String> {
        self.state
            .lock()
            .expect("fake pages lock poisoned")
            .opened
            .clone()
    }
}

#[async_trait]
impl PageSource for FakePages {
    async fn open(&self, url: &str) -> Result<Box<dyn LoadedPage>, PageError> {
        let mut state = self.state.lock().expect("fake pages lock poisoned");
        state.opened.push(url.to_owned());
        match state.pages.iter().find(|(candidate, _)| candidate == url) {
            Some((_, Ok(markdown))) => Ok(Box::new(FakeLoadedPage(markdown.clone()))),
            Some((_, Err(error))) => Err(error.clone()),
            None => Err(PageError::Failed("no fake page registered for URL".into())),
        }
    }
}

struct FakeLoadedPage(String);

#[async_trait]
impl LoadedPage for FakeLoadedPage {
    async fn markdown(
        &self,
        _selector: Option<&str>,
        _max_bytes: u32,
    ) -> Result<Option<String>, PageError> {
        Ok(Some(self.0.clone()))
    }

    async fn close(self: Box<Self>) {}
}

#[derive(Clone)]
pub struct FakeLlm {
    state: Arc<Mutex<FakeLlmState>>,
}

struct FakeLlmState {
    response: Result<String, LlmError>,
    calls: Vec<(String, String)>,
}

impl Default for FakeLlm {
    fn default() -> Self {
        Self::with_response("{}")
    }
}

impl FakeLlm {
    pub fn with_response(response: impl Into<String>) -> Self {
        Self {
            state: Arc::new(Mutex::new(FakeLlmState {
                response: Ok(response.into()),
                calls: Vec::new(),
            })),
        }
    }

    pub fn set_response(&self, response: impl Into<String>) {
        self.state.lock().expect("fake llm lock poisoned").response = Ok(response.into());
    }

    pub fn set_error(&self, error: LlmError) {
        self.state.lock().expect("fake llm lock poisoned").response = Err(error);
    }

    pub fn calls(&self) -> Vec<(String, String)> {
        self.state
            .lock()
            .expect("fake llm lock poisoned")
            .calls
            .clone()
    }
}

#[async_trait]
impl Llm for FakeLlm {
    async fn complete(&self, system: &str, user: &str) -> Result<String, LlmError> {
        let mut state = self.state.lock().expect("fake llm lock poisoned");
        state.calls.push((system.to_owned(), user.to_owned()));
        state.response.clone()
    }
}

pub struct FakeClock(AtomicI64);

impl FakeClock {
    pub fn new(unix_seconds: i64) -> Self {
        Self(AtomicI64::new(unix_seconds))
    }

    pub fn set(&self, unix_seconds: i64) {
        self.0.store(unix_seconds, Ordering::SeqCst);
    }

    pub fn advance(&self, seconds: i64) {
        self.0.fetch_add(seconds, Ordering::SeqCst);
    }
}

impl Clock for FakeClock {
    fn now_unix_seconds(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

pub fn open_with_clock(
    config: NewsConfig,
    ports: Ports,
    clock: Arc<FakeClock>,
) -> Result<News, NewsError> {
    News::open_with_clock(config, ports, clock)
}

#[derive(Debug, Clone)]
pub struct ArticleSeed {
    pub source_id: i64,
    pub url: String,
    pub title: String,
    pub translated_title: Option<String>,
    pub translated_language: Option<String>,
    pub summary: String,
}

pub fn insert_article(news: &News, article: ArticleSeed) -> Result<i64, NewsError> {
    insert_article_at(news, article, news.now())
}

pub fn insert_article_at(
    news: &News,
    article: ArticleSeed,
    discovered_at: i64,
) -> Result<i64, NewsError> {
    news.store().insert_article(ArticleInsert {
        source_id: article.source_id,
        url: article.url,
        title: article.title,
        translated_title: article.translated_title,
        translated_language: article.translated_language,
        summary: article.summary,
        published_at: None,
        discovered_at,
    })
}

pub fn next_scheduled_run(news: &News) -> Result<i64, NewsError> {
    crate::schedule::next_run_at(news.now(), &news.settings()?)
}

pub fn insert_running_run(news: &News, trigger: &str) -> Result<i64, NewsError> {
    news.store().begin_run(trigger, news.now())
}
