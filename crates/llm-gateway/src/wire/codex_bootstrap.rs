//! Holds the start of a Codex stream until the model produces something. The backend can answer 200
//! and then report an overload inside the stream; seen here, it can still move to another account.

use std::time::Duration;

use serde_json::Value;
use tokio::time::Instant;

use super::http::{extract_sse_error_detail, summarize_error_body};

const MAX_HANDSHAKE_EVENTS: usize = 16;
const MAX_HELD_BYTES: usize = 256 * 1024;
/// A queued request only sends keep-alives. Past this the stream is released as it is.
const MAX_WAIT: Duration = Duration::from_secs(4 * 60);

pub(super) enum Bootstrap {
    /// The stream goes on after `held`, the bytes already read from it.
    Open {
        held: Vec<u8>,
        resp: reqwest::Response,
    },
    /// The backend refused before any output. `at_capacity`: the model is full for this account,
    /// so asking the same account again is pointless.
    Overloaded { at_capacity: bool, detail: String },
}

#[derive(Debug, PartialEq)]
enum Line {
    /// Comment, blank line, `event:` field or queue heartbeat.
    Idle,
    Handshake,
    Overloaded {
        at_capacity: bool,
        detail: String,
    },
    /// Output, or a failure that belongs to the request: the normal stream reader handles both.
    Release,
}

pub(super) async fn hold_until_output(mut resp: reqwest::Response) -> reqwest::Result<Bootstrap> {
    let started = Instant::now();
    let mut held = Vec::new();
    let mut parsed = 0;
    let mut handshakes = 0;
    loop {
        let chunk = resp.chunk().await?;
        let ended = chunk.is_none();
        held.extend_from_slice(chunk.as_deref().unwrap_or_default());
        while parsed < held.len() {
            let rest = &held[parsed..];
            let length = match rest.iter().position(|&b| b == b'\n') {
                Some(newline) => newline + 1,
                None if ended => rest.len(),
                None => break,
            };
            let line = classify(String::from_utf8_lossy(&rest[..length]).trim());
            parsed += length;
            match line {
                Line::Idle => {}
                Line::Handshake => handshakes += 1,
                Line::Overloaded {
                    at_capacity,
                    detail,
                } => {
                    return Ok(Bootstrap::Overloaded {
                        at_capacity,
                        detail,
                    });
                }
                Line::Release => return Ok(Bootstrap::Open { held, resp }),
            }
        }
        if ended
            || handshakes > MAX_HANDSHAKE_EVENTS
            || held.len() >= MAX_HELD_BYTES
            || started.elapsed() > MAX_WAIT
        {
            return Ok(Bootstrap::Open { held, resp });
        }
    }
}

fn classify(line: &str) -> Line {
    let Some(data) = line.strip_prefix("data:").map(str::trim) else {
        return Line::Idle;
    };
    if data.is_empty() {
        return Line::Idle;
    }
    let Ok(event) = serde_json::from_str::<Value>(data) else {
        return Line::Release;
    };
    let event_type = event["type"].as_str().unwrap_or_default();
    let error = [&event["error"], &event["response"]["error"]]
        .into_iter()
        .find(|error| !error.is_null())
        .or_else(|| (event_type == "error").then_some(&event));
    if let Some(error) = error {
        return match overload(error) {
            Some(at_capacity) => Line::Overloaded {
                at_capacity,
                detail: extract_sse_error_detail(&event)
                    .unwrap_or_else(|| summarize_error_body(data)),
            },
            None => Line::Release,
        };
    }
    match event_type {
        "keepalive" => Line::Idle,
        "response.created"
        | "response.in_progress"
        | "response.metadata"
        | "codex.rate_limits"
        | "codex.response.metadata" => Line::Handshake,
        _ => Line::Release,
    }
}

/// `Some(at_capacity)` when the error is about the backend's load rather than the request.
fn overload(error: &Value) -> Option<bool> {
    let text = match error {
        Value::String(text) => text.to_ascii_lowercase(),
        _ => ["type", "code", "message"]
            .iter()
            .filter_map(|field| error[*field].as_str())
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase(),
    };
    if ["selected model is at capacity", "model_at_capacity"]
        .iter()
        .any(|marker| text.contains(marker))
    {
        return Some(true);
    }
    [
        "server_is_overloaded",
        "service_unavailable_error",
        "rate_limit_error",
        "rate_limit_exceeded",
    ]
    .iter()
    .any(|marker| text.contains(marker))
    .then_some(false)
}

#[cfg(test)]
#[path = "codex_bootstrap_tests.rs"]
mod tests;
