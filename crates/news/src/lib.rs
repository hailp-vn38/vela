//! RSS news collection and article details fetched ahead of reading.

mod address;
mod clock;
mod collect;
mod config;
mod error;
mod feed;
mod image;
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
pub use image::{PHOTO_HEIGHT, PHOTO_WIDTH};
pub use news::{News, NewsSettings, NewsSettingsPatch, Ports, Sources, Topics};
pub use ports::{Llm, LoadedPage, PageSource};
pub use store::{
    ArticleDetail, ArticlePage, ArticleQuery, ArticleSummary, Headline, HeadlineTopic, Headlines,
    NewSource, NewsSource, NewsTopic, RunStats, RunSummary, SourcePatch, TopicInput, TopicPatch,
};
