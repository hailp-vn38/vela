//! RSS news collection and article details fetched ahead of reading.

mod address;
mod clock;
mod collect;
mod config;
mod error;
mod feed;
mod news;
mod ports;
mod schedule;
mod store;
mod translate;

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;

pub use address::is_blocked_ip;
pub use config::NewsConfig;
pub use error::{LlmError, NewsError, PageError};
pub use feed::FeedItem;
pub use news::{News, NewsSettings, NewsSettingsPatch, Ports, Sources, Topics};
pub use ports::{Llm, LoadedPage, PageSource};
pub use store::{
    ArticleDetail, ArticlePage, ArticleQuery, ArticleSummary, NewSource, NewsSource, NewsTopic,
    RunStats, RunSummary, SourcePatch, TopicInput, TopicPatch,
};
