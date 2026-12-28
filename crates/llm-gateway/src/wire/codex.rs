use std::{
    collections::{BTreeMap, HashMap},
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use bytes::Bytes;
use futures_util::stream::poll_fn;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use llm_types::{
    LlmError, LlmEvent, LlmEventStream, LlmOutput, LlmRequest, ToolCall, collect_chat_stream,
    responses_input::parse_response_usage,
};

use super::codex_bootstrap::{Bootstrap, hold_until_output};
use super::codex_request::{
    build_responses_body, is_lite_model, normalize_codex_model, session_id,
};
use super::http::{
    CallDetailSink, RETRY_SECOND, apply_lease_headers, drain_next_sse_line,
    extract_sse_error_detail, parse_tool_arguments, record_call_detail, summarize_error_body,
};
use crate::{FailureKind, GatewayLease};

const DEFAULT_CODEX_FALLBACK_MODEL: &str = "gpt-5.6-terra";
const CODEX_ORIGINATOR: &str = "codex_cli_rs";
/// Resends on the same account when the backend is overloaded, and the wait before each.
const OVERLOAD_RETRIES: u32 = 3;
const OVERLOAD_DELAY_SECS: u32 = 2;

struct ModelUnsupported;

fn responses_url(endpoint_base: &str) -> String {
    let trimmed = endpoint_base.trim_end_matches('/');
    if trimmed.ends_with("/responses") {
        trimmed.to_owned()
    } else {
        format!("{trimmed}/responses")
    }
}

fn is_codex_model_unsupported_error(status: reqwest::StatusCode, body_text: &str) -> bool {
    if !matches!(status.as_u16(), 400 | 404) {
        return false;
    }
    let lower = body_text.to_ascii_lowercase();
    lower.contains("model_not_found")
        || lower.contains("not supported when using codex")
        || lower.contains("model is not supported")
        || lower.contains("does not exist")
}

/// Seconds until the account's usage window resets, from a `usage_limit_reached` body.
fn usage_reset_secs(body_text: &str, now: i64) -> Option<u64> {
    let body: Value = serde_json::from_str(body_text).ok()?;
    let error = &body["error"];
    if error["type"] != "usage_limit_reached" {
        return None;
    }
    error["resets_at"]
        .as_i64()
        .map(|at| at - now)
        .filter(|secs| *secs > 0)
        .or_else(|| error["resets_in_seconds"].as_i64().filter(|secs| *secs > 0))
        .map(i64::unsigned_abs)
}

/// Wait before resending after `status`, or `None` when it is not worth resending.
fn retry_delay(status: u16, retry: u32) -> Option<Duration> {
    let (attempts, secs) = match status {
        502 => (3, 3),
        503 => (OVERLOAD_RETRIES, OVERLOAD_DELAY_SECS),
        504 => (2, 3),
        _ => return None,
    };
    (retry <= attempts).then(|| RETRY_SECOND * secs)
}

/// Sends `body`, resending it after a transient failure. `Ok(Err(_))`: the backend does not
/// serve this model to the account.
async fn send_codex_request(
    http: &reqwest::Client,
    url: &str,
    lease: &GatewayLease,
    session_id: &str,
    body: &Value,
    err_slot: &CallDetailSink,
) -> Result<Result<reqwest::Response, ModelUnsupported>, FailureKind> {
    let model = body["model"].as_str().unwrap_or_default();
    let has_originator = lease
        .extra_headers
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("originator"));
    let mut retry = 0;
    loop {
        retry += 1;
        let mut builder =
            apply_lease_headers(http.post(url).header("Accept", "text/event-stream"), lease)
                .header("session_id", session_id);
        if !has_originator {
            builder = builder.header("originator", CODEX_ORIGINATOR);
        }
        if is_lite_model(model) {
            builder = builder.header("x-openai-internal-codex-responses-lite", "true");
        }
        let resp = match builder.json(body).send().await {
            Ok(resp) => resp,
            Err(e) => {
                record_call_detail(
                    err_slot,
                    format!(
                        "Codex HTTP request failed on account '{}' (model '{}', timeout={}, connect={})",
                        lease.account_key,
                        model,
                        e.is_timeout(),
                        e.is_connect()
                    ),
                );
                match retry_delay(502, retry) {
                    Some(delay) if !e.is_timeout() => {
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                    _ => return Err(FailureKind::Fatal),
                }
            }
        };
        let status = resp.status();
        if status.is_success() {
            return Ok(Ok(resp));
        }
        let retry_after = resp
            .headers()
            .get("retry-after")
            .and_then(|h| h.to_str().ok())
            .and_then(|s| s.trim().parse::<u64>().ok());
        let text = resp.text().await.unwrap_or_default();
        record_call_detail(
            err_slot,
            format!(
                "Codex HTTP {} on account '{}' (model '{}'): {}",
                status.as_u16(),
                lease.account_key,
                model,
                summarize_error_body(&text)
            ),
        );
        if is_codex_model_unsupported_error(status, &text) {
            return Ok(Err(ModelUnsupported));
        }
        match retry_delay(status.as_u16(), retry) {
            Some(delay) => tokio::time::sleep(delay).await,
            None => {
                let now = crate::clock::unix_seconds().unwrap_or(0);
                return Err(super::classify_codex_status(
                    status.as_u16(),
                    usage_reset_secs(&text, now).or(retry_after),
                ));
            }
        }
    }
}

fn flush_pending_tools(
    pending_tools: BTreeMap<u64, (String, String, String)>,
    tx: &mpsc::UnboundedSender<Result<LlmEvent, LlmError>>,
    account_key: &str,
    err_slot: &CallDetailSink,
) -> bool {
    for (_idx, (id, name, args)) in pending_tools {
        if !name.is_empty() {
            let Ok(arguments) = parse_tool_arguments(&args) else {
                record_call_detail(
                    err_slot,
                    format!(
                        "Codex tool '{name}' returned malformed JSON arguments on account '{account_key}'"
                    ),
                );
                let _ = tx.send(Err(LlmError::Failed));
                return false;
            };
            let _ = tx.send(Ok(LlmEvent::ToolCall(ToolCall {
                id: if id.is_empty() {
                    format!("call_{name}")
                } else {
                    id
                },
                name,
                arguments,
                signature: None,
            })));
        }
    }
    true
}

fn extract_message_item_text(item: &Value) -> String {
    let mut out = String::new();
    if let Some(content_arr) = item.get("content").and_then(Value::as_array) {
        for part in content_arr {
            let part_type = part.get("type").and_then(Value::as_str).unwrap_or("");
            if matches!(part_type, "output_text" | "text" | "")
                && let Some(t) = part.get("text").and_then(Value::as_str)
                && !t.is_empty()
            {
                out.push_str(t);
            }
        }
    } else if let Some(t) = item.get("text").and_then(Value::as_str) {
        out.push_str(t);
    }
    out
}

pub(crate) async fn open_sse_stream(
    ctx: &super::WireCtx<'_>,
    request: &LlmRequest,
) -> Result<LlmEventStream, FailureKind> {
    open_sse_stream_internal(ctx, request, None).await
}

async fn open_sse_stream_internal(
    ctx: &super::WireCtx<'_>,
    request: &LlmRequest,
    override_input: Option<&[Value]>,
) -> Result<LlmEventStream, FailureKind> {
    let super::WireCtx {
        http,
        endpoint: endpoint_base,
        lease,
        cfg: config,
        detail_sink,
        strict_completion,
        last_account,
    } = ctx;
    let err_slot = (*detail_sink).clone();
    let strict_completion = *strict_completion;
    let last_account = *last_account;
    let url = responses_url(endpoint_base);
    let (mut model, model_effort) = normalize_codex_model(&config.model);
    let session_id = session_id(&lease.account_key, &request.messages);
    let mut overloads = 0;
    let (held, mut resp) = loop {
        let body = build_responses_body(
            &model,
            model_effort.as_deref(),
            &session_id,
            config,
            request,
            override_input,
        );
        let sent = send_codex_request(http, &url, lease, &session_id, &body, &err_slot).await?;
        let Ok(resp) = sent else {
            if model == DEFAULT_CODEX_FALLBACK_MODEL {
                return Err(FailureKind::Rejected);
            }
            model = DEFAULT_CODEX_FALLBACK_MODEL.to_owned();
            continue;
        };
        let opened = hold_until_output(resp).await.map_err(|e| {
            record_call_detail(
                &err_slot,
                format!(
                    "Codex SSE stream read failed before any output on account '{}' (model '{}', timeout={})",
                    lease.account_key,
                    model,
                    e.is_timeout()
                ),
            );
            FailureKind::Fatal
        })?;
        match opened {
            Bootstrap::Open { held, resp } => break (held, resp),
            Bootstrap::Overloaded {
                at_capacity,
                detail,
            } => {
                record_call_detail(
                    &err_slot,
                    format!(
                        "Codex overloaded on account '{}' (model '{}'): {detail}",
                        lease.account_key, model
                    ),
                );
                if at_capacity || !last_account || overloads == OVERLOAD_RETRIES {
                    return Err(FailureKind::Transient);
                }
                overloads += 1;
                tokio::time::sleep(RETRY_SECOND * OVERLOAD_DELAY_SECS).await;
            }
        }
    };
    let account_key = lease.account_key.clone();

    let (tx, mut rx) = mpsc::unbounded_channel::<Result<LlmEvent, LlmError>>();
    tokio::spawn(async move {
        let mut raw_buf: Vec<u8> = Vec::new();
        let mut held = Some(Bytes::from(held));
        let mut pending_tools: BTreeMap<u64, (String, String, String)> = BTreeMap::new();
        let mut item_id_to_index: HashMap<String, u64> = HashMap::new();
        let mut next_tool_index: u64 = 0;
        let mut emitted_text = false;
        let mut seen_events: Vec<String> = Vec::new();
        let mut activity = super::http::ActivityThrottle::new();

        loop {
            let next = match held.take() {
                Some(held) => Some(Ok(Some(held))),
                None => super::http::next_chunk(&tx, &mut resp).await,
            };
            let Some(chunk) = next else {
                return;
            };
            let chunk_opt = match chunk {
                Ok(Some(c)) => Some(c),
                Ok(None) => None,
                Err(e) => {
                    record_call_detail(
                        &err_slot,
                        format!(
                            "Codex SSE stream read failed on account '{}' (model '{}', timeout={}, events_seen={:?})",
                            account_key,
                            model,
                            e.is_timeout(),
                            seen_events
                        ),
                    );
                    let _ = tx.send(Err(LlmError::Failed));
                    return;
                }
            };
            let is_eof = chunk_opt.is_none();
            if let Some(chunk) = chunk_opt {
                raw_buf.extend_from_slice(&chunk);
            } else if !raw_buf.is_empty() && !raw_buf.ends_with(b"\n") {
                raw_buf.push(b'\n');
            }

            while let Some(line) = drain_next_sse_line(&mut raw_buf) {
                if line.is_empty() {
                    continue;
                }
                if line.starts_with(':') || line.starts_with("event:") {
                    activity.maybe_emit(&tx);
                    continue;
                }
                let Some(data) = line.strip_prefix("data:") else {
                    continue;
                };
                let payload = data.trim();
                if payload == "[DONE]" {
                    if !emitted_text && pending_tools.is_empty() {
                        record_call_detail(
                            &err_slot,
                            format!(
                                "Codex SSE finished at [DONE] with empty output on account '{}' (model '{}', events_seen={:?})",
                                account_key, model, seen_events
                            ),
                        );
                    }
                    if flush_pending_tools(
                        std::mem::take(&mut pending_tools),
                        &tx,
                        &account_key,
                        &err_slot,
                    ) {
                        let _ = tx.send(Ok(LlmEvent::Finished));
                    }
                    return;
                }
                let Ok(val) = serde_json::from_str::<Value>(payload) else {
                    continue;
                };

                if let Some(event_type) = val.get("type").and_then(Value::as_str) {
                    activity.maybe_emit(&tx);
                    if seen_events.len() < 16 && !seen_events.iter().any(|s| s == event_type) {
                        seen_events.push(event_type.to_owned());
                    }
                    match event_type {
                        "response.output_text.delta" => {
                            if let Some(delta) = val.get("delta").and_then(Value::as_str)
                                && !delta.is_empty()
                            {
                                emitted_text = true;
                                let _ = tx.send(Ok(LlmEvent::TextDelta(delta.to_owned())));
                            }
                        }
                        "response.output_text.done" => {
                            if !emitted_text
                                && let Some(text) = val.get("text").and_then(Value::as_str)
                                && !text.is_empty()
                            {
                                emitted_text = true;
                                let _ = tx.send(Ok(LlmEvent::TextDelta(text.to_owned())));
                            }
                        }
                        "response.output_item.added" => {
                            if let Some(item) = val.get("item")
                                && matches!(
                                    item.get("type").and_then(Value::as_str),
                                    Some("function_call" | "custom_tool_call")
                                )
                            {
                                let idx = val
                                    .get("output_index")
                                    .and_then(Value::as_u64)
                                    .unwrap_or_else(|| {
                                        let assigned = next_tool_index;
                                        next_tool_index += 1;
                                        assigned
                                    });
                                next_tool_index = next_tool_index.max(idx + 1);
                                if let Some(item_id) = item.get("id").and_then(Value::as_str)
                                    && !item_id.is_empty()
                                {
                                    item_id_to_index.insert(item_id.to_owned(), idx);
                                }
                                let entry = pending_tools.entry(idx).or_default();
                                if let Some(call_id) = item.get("call_id").and_then(Value::as_str)
                                    && !call_id.is_empty()
                                {
                                    entry.0 = call_id.to_owned();
                                }
                                if let Some(name) = item.get("name").and_then(Value::as_str)
                                    && !name.is_empty()
                                {
                                    entry.1 = name.to_owned();
                                }
                                if let Some(args) = item.get("arguments").and_then(Value::as_str)
                                    && !args.is_empty()
                                {
                                    entry.2.push_str(args);
                                }
                            }
                        }
                        "response.function_call_arguments.delta"
                        | "response.custom_tool_call_input.delta" => {
                            if let Some(delta) = val.get("delta").and_then(Value::as_str)
                                && !delta.is_empty()
                            {
                                let idx = val
                                    .get("item_id")
                                    .and_then(Value::as_str)
                                    .and_then(|id| item_id_to_index.get(id).copied())
                                    .or_else(|| val.get("output_index").and_then(Value::as_u64))
                                    .unwrap_or(0);
                                pending_tools.entry(idx).or_default().2.push_str(delta);
                            }
                        }
                        "response.output_item.done" => {
                            if let Some(item) = val.get("item") {
                                let item_type = item.get("type").and_then(Value::as_str);
                                if matches!(item_type, Some("function_call" | "custom_tool_call")) {
                                    let idx = item
                                        .get("id")
                                        .and_then(Value::as_str)
                                        .and_then(|id| item_id_to_index.get(id).copied())
                                        .or_else(|| val.get("output_index").and_then(Value::as_u64))
                                        .unwrap_or(0);
                                    let entry = pending_tools.entry(idx).or_default();
                                    if entry.0.is_empty()
                                        && let Some(call_id) =
                                            item.get("call_id").and_then(Value::as_str)
                                    {
                                        entry.0 = call_id.to_owned();
                                    }
                                    if entry.1.is_empty()
                                        && let Some(name) = item.get("name").and_then(Value::as_str)
                                    {
                                        entry.1 = name.to_owned();
                                    }
                                    if entry.2.is_empty()
                                        && let Some(args) =
                                            item.get("arguments").and_then(Value::as_str)
                                        && !args.is_empty()
                                    {
                                        entry.2 = args.to_owned();
                                    }
                                } else if item_type == Some("message") && !emitted_text {
                                    let fallback_text = extract_message_item_text(item);
                                    if !fallback_text.is_empty() {
                                        emitted_text = true;
                                        let _ = tx.send(Ok(LlmEvent::TextDelta(fallback_text)));
                                    }
                                }
                            }
                        }
                        "response.completed" | "response.done" => {
                            let resp_obj = val.get("response");
                            let resp_status = resp_obj
                                .and_then(|r| r.get("status"))
                                .and_then(Value::as_str)
                                .unwrap_or("completed");
                            if resp_status == "failed"
                                || resp_obj
                                    .and_then(|r| r.get("error"))
                                    .is_some_and(|e| !e.is_null())
                            {
                                let detail = extract_sse_error_detail(&val)
                                    .unwrap_or_else(|| format!("response status='{resp_status}'"));
                                record_call_detail(
                                    &err_slot,
                                    format!(
                                        "Codex {event_type} reported failure on account '{}' (model '{}'): {}",
                                        account_key, model, detail
                                    ),
                                );
                                let _ = tx.send(Err(LlmError::Failed));
                                return;
                            }
                            let mut output_types = Vec::new();
                            if let Some(output_arr) = resp_obj
                                .and_then(|r| r.get("output"))
                                .and_then(Value::as_array)
                            {
                                for (idx_pos, item) in output_arr.iter().enumerate() {
                                    let itype = item
                                        .get("type")
                                        .and_then(Value::as_str)
                                        .unwrap_or("unknown");
                                    output_types.push(itype.to_owned());
                                    if itype == "message" && !emitted_text {
                                        let fallback_text = extract_message_item_text(item);
                                        if !fallback_text.is_empty() {
                                            emitted_text = true;
                                            let _ = tx.send(Ok(LlmEvent::TextDelta(fallback_text)));
                                        }
                                    } else if matches!(itype, "function_call" | "custom_tool_call")
                                        && pending_tools.is_empty()
                                    {
                                        let call_id = item
                                            .get("call_id")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_owned();
                                        let name = item
                                            .get("name")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_owned();
                                        let args = item
                                            .get("arguments")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_owned();
                                        if !name.is_empty() {
                                            pending_tools
                                                .insert(idx_pos as u64, (call_id, name, args));
                                        }
                                    }
                                }
                            }
                            if !emitted_text && pending_tools.is_empty() {
                                let inc = extract_sse_error_detail(&val);
                                record_call_detail(
                                    &err_slot,
                                    format!(
                                        "Codex {event_type} produced no text or tool_calls on account '{}' (model '{}', status='{}', output_items={:?}, detail={:?})",
                                        account_key, model, resp_status, output_types, inc
                                    ),
                                );
                            }
                            if flush_pending_tools(
                                std::mem::take(&mut pending_tools),
                                &tx,
                                &account_key,
                                &err_slot,
                            ) {
                                if let Some(usage) = resp_obj.and_then(parse_response_usage) {
                                    let _ = tx.send(Ok(LlmEvent::Usage(usage)));
                                }
                                let _ = tx.send(Ok(LlmEvent::Finished));
                            }
                            return;
                        }
                        "response.incomplete" => {
                            let detail = extract_sse_error_detail(&val)
                                .unwrap_or_else(|| "response.incomplete".to_owned());
                            record_call_detail(
                                &err_slot,
                                format!(
                                    "Codex response.incomplete on account '{}' (model '{}'): {}",
                                    account_key, model, detail
                                ),
                            );
                            if strict_completion || (!emitted_text && pending_tools.is_empty()) {
                                let _ = tx.send(Err(LlmError::Failed));
                                return;
                            }
                            if flush_pending_tools(
                                std::mem::take(&mut pending_tools),
                                &tx,
                                &account_key,
                                &err_slot,
                            ) {
                                let _ = tx.send(Ok(LlmEvent::Finished));
                            }
                            return;
                        }
                        "error" | "response.failed" => {
                            let detail = extract_sse_error_detail(&val)
                                .unwrap_or_else(|| summarize_error_body(payload));
                            record_call_detail(
                                &err_slot,
                                format!(
                                    "Codex SSE {event_type} on account '{}' (model '{}'): {}",
                                    account_key, model, detail
                                ),
                            );
                            let _ = tx.send(Err(LlmError::Failed));
                            return;
                        }
                        _ => {}
                    }
                    continue;
                }

                if val.get("error").is_some_and(|e| !e.is_null()) {
                    let detail = extract_sse_error_detail(&val)
                        .unwrap_or_else(|| summarize_error_body(payload));
                    record_call_detail(
                        &err_slot,
                        format!(
                            "Codex SSE error payload on account '{}' (model '{}'): {}",
                            account_key, model, detail
                        ),
                    );
                    let _ = tx.send(Err(LlmError::Failed));
                    return;
                }

                // Fallback support for standard Chat Completions SSE chunks if returned by a custom proxy
                if let Some(choices) = val.get("choices").and_then(Value::as_array) {
                    for choice in choices {
                        if let Some(delta) = choice.get("delta")
                            && let Some(content) = delta.get("content").and_then(Value::as_str)
                            && !content.is_empty()
                        {
                            emitted_text = true;
                            let _ = tx.send(Ok(LlmEvent::TextDelta(content.to_owned())));
                        }
                    }
                }
            }

            if is_eof {
                break;
            }
        }

        if strict_completion {
            return;
        }

        if !emitted_text && pending_tools.is_empty() {
            record_call_detail(
                &err_slot,
                format!(
                    "Codex SSE stream closed without response.completed or output on account '{}' (model '{}', events_seen={:?})",
                    account_key, model, seen_events
                ),
            );
        }
        if flush_pending_tools(pending_tools, &tx, &account_key, &err_slot) {
            let _ = tx.send(Ok(LlmEvent::Finished));
        }
    });

    Ok(Box::pin(poll_fn(move |cx| rx.poll_recv(cx))))
}

pub(crate) async fn execute_vision(
    ctx: &super::WireCtx<'_>,
    prompt: &str,
    image_bytes: &[u8],
    mime_type: &str,
) -> Result<LlmOutput, FailureKind> {
    let data_url = format!(
        "data:{mime_type};base64,{}",
        BASE64_STANDARD.encode(image_bytes)
    );
    let vision_input = [json!({
        "type": "message",
        "role": "user",
        "content": [
            { "type": "input_text", "text": prompt },
            { "type": "input_image", "image_url": data_url, "detail": "auto" }
        ]
    })];
    let dummy_req = LlmRequest::text_turn(prompt.to_owned());
    let stream = open_sse_stream_internal(ctx, &dummy_req, Some(&vision_input)).await?;
    let out = collect_chat_stream(stream)
        .await
        .map_err(|_| FailureKind::Fatal)?;
    if let LlmOutput::Text(ref t) = out
        && t.trim().is_empty()
    {
        return Err(FailureKind::Fatal);
    }
    Ok(out)
}

#[cfg(test)]
#[path = "codex_tests.rs"]
mod tests;
