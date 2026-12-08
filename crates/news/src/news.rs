use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::ports::Llm;
use crate::{
    ArticlePage, ArticleQuery, NewSource, NewsConfig, NewsError, NewsSource, NewsTopic, PageSource,
    SourcePatch, TopicInput, TopicPatch, address,
    clock::{Clock, SystemClock},
    store::Store,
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
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NewsSettingsPatch {
    pub refresh_times: Option<Vec<String>>,
    pub timezone: Option<String>,
    pub target_language: Option<String>,
    pub llm_enabled: Option<bool>,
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
        let store = Store::open(&config.db_path, clock.now_unix_seconds())?;
        Ok(Self {
            inner: Arc::new(NewsInner {
                config,
                ports,
                store,
                clock,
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
        self.inner.store.update_settings(patch)
    }

    pub fn articles(&self, query: &ArticleQuery) -> Result<ArticlePage, NewsError> {
        let settings = self.settings()?;
        self.inner.store.articles(query, &settings.target_language)
    }

    pub(crate) fn now(&self) -> i64 {
        self.inner.clock.now_unix_seconds()
    }

    pub(crate) fn store(&self) -> &Store {
        &self.inner.store
    }

    #[allow(dead_code)]
    pub(crate) fn ports(&self) -> &Ports {
        &self.inner.ports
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
