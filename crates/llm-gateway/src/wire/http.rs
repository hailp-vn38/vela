use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use serde_json::{Value, json};
use tokio::{sync::mpsc, time::Instant};

use bytes::Bytes;
use llm_types::{LlmError, LlmEvent};

use crate::{FailureKind, GatewayLease};

/// Length of one backoff second. Tests do not wait for real.
pub(super) const RETRY_SECOND: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 1000 });

pub type CallDetailSink = Arc<Mutex<Option<String>>>;

#[derive(Default)]
pub struct ActivityThrottle {
    last_emitted: Option<Instant>,
}

impl ActivityThrottle {
    pub fn new() -> Self {
        Self { last_emitted: None }
    }

    pub fn maybe_emit(&mut self, tx: &mpsc::UnboundedSender<Result<LlmEvent, LlmError>>) {
        let now = Instant::now();
        let should_emit = match self.last_emitted {
            None => true,
            Some(prev) => now.duration_since(prev) >= Duration::from_secs(1),
        };
        if should_emit {
            self.last_emitted = Some(now);
            let _ = tx.send(Ok(LlmEvent::Activity));
        }
    }
}

/// Next body chunk of a streaming response. `None`: the receiver is gone, so the reader task stops
/// and dropping the response closes the request.
pub(crate) async fn next_chunk(
    tx: &mpsc::UnboundedSender<Result<LlmEvent, LlmError>>,
    resp: &mut reqwest::Response,
) -> Option<reqwest::Result<Option<Bytes>>> {
    tokio::select! {
        biased;
        () = tx.closed() => None,
        chunk = resp.chunk() => Some(chunk),
    }
}

pub fn new_call_detail_sink() -> CallDetailSink {
    Arc::new(Mutex::new(None))
}

pub(crate) fn record_call_detail(slot: &CallDetailSink, detail: impl Into<String>) {
    let text = detail.into();
    let trimmed = text.trim();
    if !trimmed.is_empty() {
        *slot.lock().unwrap_or_else(|p| p.into_inner()) = Some(trimmed.to_owned());
    }
}

pub fn take_call_detail(slot: &CallDetailSink) -> Option<String> {
    slot.lock().unwrap_or_else(|p| p.into_inner()).take()
}

/// Drains a single `\n`-terminated SSE line from a raw byte buffer and decodes it as UTF-8.
/// Buffering raw bytes until `b'\n'` (`0x0A`) ensures multi-byte UTF-8 characters (such as
/// Vietnamese diacritics or `Ö`) split across HTTP/2 DATA frames never fail UTF-8 decoding.
pub fn drain_next_sse_line(raw_buf: &mut Vec<u8>) -> Option<String> {
    let newline_pos = raw_buf.iter().position(|&b| b == b'\n')?;
    let line_bytes: Vec<u8> = raw_buf.drain(..=newline_pos).collect();
    Some(String::from_utf8_lossy(&line_bytes).trim().to_owned())
}

pub(crate) fn summarize_error_body(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "empty error body".to_owned();
    }
    if let Ok(val) = serde_json::from_str::<Value>(trimmed)
        && let Some(extracted) = extract_sse_error_detail(&val)
    {
        return extracted;
    }
    let single_line: String = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    if single_line.chars().count() > 200 {
        let head: String = single_line.chars().take(200).collect();
        format!("{head}...")
    } else {
        single_line
    }
}

pub(crate) fn extract_sse_error_detail(val: &Value) -> Option<String> {
    if let Some(err_obj) = val
        .get("error")
        .or_else(|| val.get("response").and_then(|r| r.get("error")))
    {
        if let Some(s) = err_obj.as_str()
            && !s.trim().is_empty()
        {
            return Some(s.trim().to_owned());
        }
        if err_obj.is_object() {
            let code = err_obj
                .get("code")
                .and_then(Value::as_str)
                .or_else(|| err_obj.get("type").and_then(Value::as_str))
                .unwrap_or("error");
            let msg = err_obj
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("upstream reported error");
            // Google puts the real cause (quota, rate limit, capacity) in `details[].reason`.
            let reasons: Vec<&str> = err_obj
                .get("details")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|d| d.get("reason").and_then(Value::as_str))
                .collect();
            if !reasons.is_empty() {
                return Some(format!("{code}: {msg} (reason={})", reasons.join(",")));
            }
            return Some(format!("{code}: {msg}"));
        }
    }
    if let Some(inc) = val.get("incomplete_details").or_else(|| {
        val.get("response")
            .and_then(|r| r.get("incomplete_details"))
    }) && let Some(reason) = inc.get("reason").and_then(Value::as_str)
        && !reason.trim().is_empty()
    {
        return Some(format!("incomplete response (reason={})", reason.trim()));
    }
    if let Some(msg) = val.get("message").and_then(Value::as_str)
        && !msg.trim().is_empty()
    {
        let code = val.get("code").and_then(Value::as_str).unwrap_or("error");
        return Some(format!("{code}: {}", msg.trim()));
    }
    None
}

pub(crate) fn apply_lease_headers(
    mut builder: reqwest::RequestBuilder,
    lease: &GatewayLease,
) -> reqwest::RequestBuilder {
    builder = builder.bearer_auth(lease.access_token.expose());
    for (k, v) in &lease.extra_headers {
        builder = builder.header(k, v);
    }
    builder
}

pub(crate) async fn check_wire_status(
    resp: reqwest::Response,
    detail_sink: &CallDetailSink,
    vendor: &str,
    lease: &GatewayLease,
    model: &str,
) -> Result<reqwest::Response, FailureKind> {
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }
    let retry_after = resp
        .headers()
        .get("retry-after")
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok());
    let summary = summarize_error_body(&resp.text().await.unwrap_or_default());
    record_call_detail(
        detail_sink,
        format!(
            "{vendor} HTTP {} on account '{}' (model '{}'): {summary}",
            status.as_u16(),
            lease.account_key,
            model
        ),
    );
    Err(super::classify_default_status(status.as_u16(), retry_after))
}

pub(crate) fn parse_tool_arguments(raw: &str) -> Result<Value, LlmError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_str(trimmed).map_err(|_| LlmError::Failed)
}
