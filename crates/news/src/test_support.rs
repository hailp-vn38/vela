use std::collections::HashMap;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicI64, Ordering},
};
use std::time::Duration;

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
    pages: Vec<FakePage>,
    opened: Vec<String>,
    markdown_requests: Vec<FakeMarkdownRequest>,
}

struct FakePage {
    url: String,
    result: Result<String, PageError>,
    selector_markdown: HashMap<String, Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeMarkdownRequest {
    pub url: String,
    pub selector: Option<String>,
    pub max_bytes: u32,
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
            .push(FakePage {
                url: url.into(),
                result: Ok(markdown.into()),
                selector_markdown: HashMap::new(),
            });
    }

    pub fn add_error(&self, url: impl Into<String>, error: PageError) {
        self.state
            .lock()
            .expect("fake pages lock poisoned")
            .pages
            .push(FakePage {
                url: url.into(),
                result: Err(error),
                selector_markdown: HashMap::new(),
            });
    }

    pub fn opened_urls(&self) -> Vec<String> {
        self.state
            .lock()
            .expect("fake pages lock poisoned")
            .opened
            .clone()
    }

    pub fn add_selector_markdown(
        &self,
        url: &str,
        selector: impl Into<String>,
        markdown: impl Into<String>,
    ) {
        let mut state = self.state.lock().expect("fake pages lock poisoned");
        let page = state
            .pages
            .iter_mut()
            .rev()
            .find(|page| page.url == url)
            .expect("fake page must be registered before adding selector Markdown");
        page.selector_markdown
            .insert(selector.into(), Some(markdown.into()));
    }

    pub fn add_selector_miss(&self, url: &str, selector: impl Into<String>) {
        let mut state = self.state.lock().expect("fake pages lock poisoned");
        let page = state
            .pages
            .iter_mut()
            .rev()
            .find(|page| page.url == url)
            .expect("fake page must be registered before adding a selector miss");
        page.selector_markdown.insert(selector.into(), None);
    }

    pub fn markdown_requests(&self) -> Vec<FakeMarkdownRequest> {
        self.state
            .lock()
            .expect("fake pages lock poisoned")
            .markdown_requests
            .clone()
    }
}

#[async_trait]
impl PageSource for FakePages {
    async fn open(&self, url: &str) -> Result<Box<dyn LoadedPage>, PageError> {
        let mut state = self.state.lock().expect("fake pages lock poisoned");
        state.opened.push(url.to_owned());
        match state.pages.iter().rev().find(|page| page.url == url) {
            Some(page) => match &page.result {
                Ok(markdown) => Ok(Box::new(FakeLoadedPage {
                    url: url.to_owned(),
                    markdown: markdown.clone(),
                    selector_markdown: page.selector_markdown.clone(),
                    state: Arc::clone(&self.state),
                })),
                Err(error) => Err(error.clone()),
            },
            None => Err(PageError::Failed("no fake page registered for URL".into())),
        }
    }
}

struct FakeLoadedPage {
    url: String,
    markdown: String,
    selector_markdown: HashMap<String, Option<String>>,
    state: Arc<Mutex<FakePagesState>>,
}

#[async_trait]
impl LoadedPage for FakeLoadedPage {
    async fn markdown(
        &self,
        selector: Option<&str>,
        max_bytes: u32,
    ) -> Result<Option<String>, PageError> {
        let result = match selector.and_then(|selector| self.selector_markdown.get(selector)) {
            Some(markdown) => markdown.clone(),
            None => Some(self.markdown.clone()),
        };
        self.state
            .lock()
            .expect("fake pages lock poisoned")
            .markdown_requests
            .push(FakeMarkdownRequest {
                url: self.url.clone(),
                selector: selector.map(str::to_owned),
                max_bytes,
            });
        tokio::task::yield_now().await;
        Ok(result)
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
    providers: Vec<String>,
    delay: Duration,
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
                providers: Vec::new(),
                delay: Duration::ZERO,
            })),
        }
    }

    pub fn set_response(&self, response: impl Into<String>) {
        self.state.lock().expect("fake llm lock poisoned").response = Ok(response.into());
    }

    pub fn set_error(&self, error: LlmError) {
        self.state.lock().expect("fake llm lock poisoned").response = Err(error);
    }

    pub fn set_delay(&self, delay: Duration) {
        self.state.lock().expect("fake llm lock poisoned").delay = delay;
    }

    /// The provider key passed with each call, in call order.
    pub fn providers(&self) -> Vec<String> {
        self.state
            .lock()
            .expect("fake llm lock poisoned")
            .providers
            .clone()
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
    async fn complete(&self, provider: &str, system: &str, user: &str) -> Result<String, LlmError> {
        let (response, delay) = {
            let mut state = self.state.lock().expect("fake llm lock poisoned");
            state.calls.push((system.to_owned(), user.to_owned()));
            state.providers.push(provider.to_owned());
            (state.response.clone(), state.delay)
        };
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        response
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
        image_url: None,
    })
}

pub fn next_scheduled_run(news: &News) -> Result<i64, NewsError> {
    crate::schedule::next_run_at(news.now(), &news.settings()?)
}

pub fn insert_running_run(news: &News, trigger: &str) -> Result<i64, NewsError> {
    news.store().begin_run(trigger, news.now())
}
