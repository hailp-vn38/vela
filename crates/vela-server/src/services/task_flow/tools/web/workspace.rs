use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use orchestrator_agent_rs::{HostTool, ToolContext, ToolError};

use super::tool::web_host_tools;
use crate::services::task_flow::tools::host::host_tool_err;

fn validate_http_url(url: &str) -> Result<(), ToolError> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(host_tool_err(
            "INVALID_URL",
            "Chỉ hỗ trợ URL http:// hoặc https://",
        ));
    }
    if url.chars().any(char::is_whitespace) {
        return Err(host_tool_err(
            "INVALID_URL",
            "URL không được chứa khoảng trắng",
        ));
    }
    Ok(())
}

/// Bộ nhớ đệm và thư mục lưu HTML nguyên bản cho các tool HTML dùng chung.
#[allow(dead_code)] // raw_dir là một phần giao diện workspace
pub struct HtmlWorkspace {
    raw_dir: PathBuf,
    cache: Mutex<HashMap<String, String>>,
}

#[allow(dead_code)] // raw_dir/host_tools là API công khai cho host
impl HtmlWorkspace {
    pub fn new(raw_dir: impl Into<PathBuf>) -> Self {
        Self {
            raw_dir: raw_dir.into(),
            cache: Mutex::new(HashMap::new()),
        }
    }

    /// Đường dẫn thư mục lưu các bản snapshot HTML tải về.
    pub fn raw_dir(&self) -> &Path {
        &self.raw_dir
    }

    /// Nạp sẵn nội dung HTML vào bộ nhớ đệm cho một `url` (hữu ích khi test hoặc khi host đã tải HTML trước).
    pub fn insert_cached_html(&self, url: impl Into<String>, html: impl Into<String>) {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(url.into(), html.into());
    }

    /// Xuất toàn bộ 6 `HostTool` xử lý Web/HTML gắn với `Arc<HtmlWorkspace>`.
    pub fn host_tools(self: &Arc<Self>) -> Vec<Arc<dyn HostTool>> {
        web_host_tools(Arc::clone(self))
    }

    /// Lấy HTML từ cache hoặc tải mới bằng `curl` (blocking, chỉ lưu trong RAM).
    fn fetch_blocking(&self, url: &str) -> Result<(String, bool), ToolError> {
        validate_http_url(url)?;
        if let Some(cached) = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(url)
            .cloned()
        {
            return Ok((cached, true));
        }
        let output = std::process::Command::new("curl")
            .args([
                "-sSL",
                "--compressed",
                "--max-time",
                "30",
                "-A",
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36",
                "--",
            ])
            .arg(url)
            .output()
            .map_err(|e| host_tool_err("CURL_UNAVAILABLE", format!("Không chạy được curl: {e}")))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(host_tool_err(
                "FETCH_FAILED",
                format!("curl thất bại ({}): {}", output.status, stderr.trim()),
            ));
        }
        let html = String::from_utf8_lossy(&output.stdout).into_owned();
        if html.trim().is_empty() {
            return Err(host_tool_err("EMPTY_HTML", "Trang trả về nội dung rỗng"));
        }
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(url.to_string(), html.clone());
        Ok((html, false))
    }

    pub async fn get_or_fetch(
        self: &Arc<Self>,
        ctx: &ToolContext,
        url: &str,
    ) -> Result<(String, bool), ToolError> {
        let ws = self.clone();
        let u = url.to_string();
        let (html, from_cache) = tokio::task::spawn_blocking(move || ws.fetch_blocking(&u))
            .await
            .map_err(|e| host_tool_err("INTERNAL", e.to_string()))??;
        if !from_cache {
            ctx.progress(&format!("Đã tải HTML ({} bytes)", html.len()));
        }
        Ok((html, from_cache))
    }
}
