use async_trait::async_trait;

use crate::{LlmError, PageError};

#[async_trait]
pub trait PageSource: Send + Sync {
    async fn open(&self, url: &str) -> Result<Box<dyn LoadedPage>, PageError>;
}

#[async_trait]
pub trait LoadedPage: Send + Sync {
    async fn markdown(
        &self,
        selector: Option<&str>,
        max_bytes: u32,
    ) -> Result<Option<String>, PageError>;

    async fn close(self: Box<Self>);
}

#[async_trait]
pub trait Llm: Send + Sync {
    /// `provider` is `NewsSettings::llm_provider`; empty means the host's default.
    async fn complete(&self, provider: &str, system: &str, user: &str) -> Result<String, LlmError>;
}
