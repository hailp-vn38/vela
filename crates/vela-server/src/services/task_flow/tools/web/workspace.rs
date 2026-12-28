use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use orchestrator::{ToolContext, ToolError};
use web_crawl::{
    FetchError, FetchKind, FetchRequest, FetchedPage, HttpFetcher, HttpFetcherConfig, PageFetcher,
};

use crate::services::task_flow::tools::host::host_tool_err;

/// Đủ lâu để một Task bóc tách cùng trang bằng nhiều tool; Task sau đọc lại bản mới.
const CACHE_TTL: Duration = Duration::from_secs(10 * 60);
/// Trang host đã render thì tải lại chỉ được vỏ rỗng, nên giữ lâu hơn cả một Task.
const RENDERED_TTL: Duration = Duration::from_secs(3 * 60 * 60);
const MAX_CACHE_BYTES: usize = 32 * 1024 * 1024;
const MAX_PAGE_BYTES: usize = 8 * 1024 * 1024;
const FETCH_TIMEOUT: Duration = Duration::from_secs(30);
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36";

struct CachedHtml {
    html: String,
    expires_at: Instant,
}

/// Bộ nhớ đệm HTML nguyên bản (trong RAM) dùng chung cho các tool HTML. Trang được tải qua
/// `HttpFetcher`, nên địa chỉ nội bộ bị chặn ở cả URL đầu, redirect và DNS.
pub struct HtmlWorkspace {
    cache: Mutex<HashMap<String, CachedHtml>>,
    fetcher: HttpFetcher,
}

impl Default for HtmlWorkspace {
    fn default() -> Self {
        Self {
            cache: Mutex::default(),
            fetcher: HttpFetcher::new(HttpFetcherConfig {
                timeout: FETCH_TIMEOUT,
                max_html_bytes: MAX_PAGE_BYTES,
                user_agent: USER_AGENT.into(),
                max_redirects: 8,
                auth: None,
            }),
        }
    }
}

impl HtmlWorkspace {
    /// Nạp nội dung HTML vào bộ nhớ đệm cho một `url` (host đã render trang, hoặc test).
    pub fn insert_cached_html(&self, url: impl Into<String>, html: impl Into<String>) {
        self.insert(url.into(), html.into(), RENDERED_TTL);
    }

    fn insert(&self, url: String, html: String, ttl: Duration) {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let entry = CachedHtml {
            html,
            expires_at: Instant::now() + ttl,
        };
        cache.insert(url, entry);
        cache.retain(|_, page| page.expires_at > Instant::now());
        while cache.values().map(|page| page.html.len()).sum::<usize>() > MAX_CACHE_BYTES {
            let oldest = cache.iter().min_by_key(|(_, page)| page.expires_at);
            let Some(url) = oldest.map(|(url, _)| url.clone()) else {
                break;
            };
            cache.remove(&url);
        }
    }

    fn cached(&self, url: &str) -> Option<String> {
        let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let page = cache.get(url)?;
        (page.expires_at > Instant::now()).then(|| page.html.clone())
    }

    /// Trả HTML và cờ "lấy từ bộ nhớ đệm".
    pub async fn get_or_fetch(
        self: &Arc<Self>,
        ctx: &ToolContext,
        url: &str,
    ) -> Result<(String, bool), ToolError> {
        if let Some(html) = self.cached(url) {
            return Ok((html, true));
        }
        let html = self.fetch(url).await?;
        ctx.progress(&format!("Đã tải HTML ({} bytes)", html.len()));
        self.insert(url.to_owned(), html.clone(), CACHE_TTL);
        Ok((html, false))
    }

    async fn fetch(&self, url: &str) -> Result<String, ToolError> {
        let invalid = |_| host_tool_err("INVALID_URL", "URL không hợp lệ");
        let request = FetchRequest {
            url: url::Url::parse(url).map_err(invalid)?,
            kind: FetchKind::Document,
            validators: None,
        };
        match self.fetcher.fetch(request).await {
            Ok(FetchedPage::Body { html, .. }) if !html.trim().is_empty() => Ok(html),
            Ok(_) => Err(host_tool_err("EMPTY_HTML", "Trang trả về nội dung rỗng")),
            Err(FetchError::Blocked(reason)) => Err(host_tool_err("URL_BLOCKED", reason)),
            Err(error) => Err(host_tool_err("FETCH_FAILED", error.to_string())),
        }
    }
}

#[cfg(test)]
#[path = "workspace_tests.rs"]
mod tests;
