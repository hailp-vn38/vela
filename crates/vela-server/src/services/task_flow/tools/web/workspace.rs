use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use orchestrator::{ToolContext, ToolError};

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

/// Bộ nhớ đệm HTML nguyên bản (trong RAM) dùng chung cho các tool HTML.
#[derive(Default)]
pub struct HtmlWorkspace {
    cache: Mutex<HashMap<String, String>>,
}

impl HtmlWorkspace {
    /// Nạp sẵn nội dung HTML vào bộ nhớ đệm cho một `url` (hữu ích khi test hoặc khi host đã tải HTML trước).
    pub fn insert_cached_html(&self, url: impl Into<String>, html: impl Into<String>) {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(url.into(), html.into());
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
