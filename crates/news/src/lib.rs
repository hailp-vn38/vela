//! RSS news collection and on-demand article details.

mod address;
mod clock;
mod config;
mod error;
mod news;
mod ports;
mod store;

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;

pub use config::NewsConfig;
pub use error::{LlmError, NewsError, PageError};
pub use news::{News, NewsSettings, NewsSettingsPatch, Ports, Sources, Topics};
pub use ports::{Llm, LoadedPage, PageSource};
pub use store::{
    ArticlePage, ArticleQuery, ArticleSummary, NewSource, NewsSource, NewsTopic, SourcePatch,
    TopicInput, TopicPatch,
};
