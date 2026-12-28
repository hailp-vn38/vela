use std::{collections::HashMap, time::Duration};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use futures_util::stream::poll_fn;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use llm_types::{
    ChatMessage, LlmError, LlmEvent, LlmEventStream, LlmOutput, LlmRequest, TokenUsage, ToolCall,
};

use super::gemini_identity::{envelope_identity, session_id};
use super::gemini_prompt::{is_prompt_refusal, move_system_to_contents, system_instruction};
use super::http::{
    CallDetailSink, apply_lease_headers, drain_next_sse_line, record_call_detail,
    summarize_error_body,
};
use crate::{
    FailureKind, GatewayLease, gateway::CallOptions, vendors::gemini::ANTIGRAVITY_USER_AGENT,
};

const MAX_OUTPUT_TOKENS: u32 = 64_000;
const MAX_RETRIES: u32 = 3;
/// Longest `retry-after` worth waiting for on the same account.
const MAX_RETRY_AFTER_SECS: u64 = 10;
/// Length of one backoff second. Tests do not wait for real.
const RETRY_SECOND: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 1000 });

pub(crate) fn resolve_gemini_model_and_thinking(
    raw_model: &str,
    reasoning_effort: Option<&str>,
) -> (String, Option<String>) {
    let trimmed = raw_model.trim();
    for suffix in ["(high)", "(medium)", "(low)", "(minimal)"] {
        if let Some(stem) = trimmed.strip_suffix(suffix) {
            let level = suffix.trim_matches(|c| c == '(' || c == ')').to_owned();
            return (stem.trim().to_ascii_lowercase(), Some(level));
        }
    }
    let lower = trimmed.to_ascii_lowercase();
    let effort = reasoning_effort
        .map(str::trim)
        .map(str::to_ascii_lowercase)
        .filter(|e| matches!(e.as_str(), "minimal" | "low" | "medium" | "high"));

    match lower.as_str() {
        "gemini-4-argon" => {
            let lvl = effort.unwrap_or_else(|| "high".to_owned());
            (format!("gemini-4-argon-{lvl}"), Some(lvl))
        }
        "gemini-4-argon-high" | "gemini-4-argon-medium" | "gemini-4-argon-low" => {
            let lvl = lower.rsplit('-').next().unwrap_or("high").to_owned();
            (lower, Some(lvl))
        }
        "gemini-3.8-flash" => {
            let lvl = effort.unwrap_or_else(|| "medium".to_owned());
            (format!("gemini-3.8-flash-{lvl}"), Some(lvl))
        }
        "gemini-3.8-flash-high" | "gemini-3.8-flash-medium" | "gemini-3.8-flash-low" => {
            let lvl = lower.rsplit('-').next().unwrap_or("medium").to_owned();
            (lower, Some(lvl))
        }
        "gemini-3.7-flash" => {
            let lvl = effort.unwrap_or_else(|| "medium".to_owned());
            ("gemini-3.7-flash-tiered".to_owned(), Some(lvl))
        }
        "gemini-3.7-flash-high" | "gemini-3.7-flash-medium" | "gemini-3.7-flash-low" => {
            let lvl = lower.rsplit('-').next().unwrap_or("medium").to_owned();
            ("gemini-3.7-flash-tiered".to_owned(), Some(lvl))
        }
        "gemini-3.6-flash" => {
            let lvl = effort.unwrap_or_else(|| "medium".to_owned());
            ("gemini-3.6-flash-tiered".to_owned(), Some(lvl))
        }
        "gemini-3.6-flash-high" | "gemini-3.6-flash-medium" | "gemini-3.6-flash-low" => {
            let lvl = lower.rsplit('-').next().unwrap_or("medium").to_owned();
            ("gemini-3.6-flash-tiered".to_owned(), Some(lvl))
        }
        "gemini-3.1-pro-high" | "gemini-pro-agent" => ("gemini-pro-agent".to_owned(), effort),
        "gemini-3.1-pro-low" => ("gemini-3.1-pro-low".to_owned(), Some("low".to_owned())),
        "gemini-3-flash" => ("gemini-3-flash-agent".to_owned(), effort),
        _ => (lower, effort),
    }
}

fn build_v1internal_url(endpoint_base: &str, action: &str, sse: bool) -> String {
    let trimmed = endpoint_base.trim_end_matches('/');
    let suffix = if sse {
        format!(":{action}?alt=sse")
    } else {
        format!(":{action}")
    };
    if trimmed.contains(":streamGenerateContent") || trimmed.contains(":generateContent") {
        trimmed.to_owned()
    } else if trimmed.ends_with("/v1internal") {
        format!("{trimmed}{suffix}")
    } else {
        format!("{trimmed}/v1internal{suffix}")
    }
}

/// The account's Cloud Code project. Google answers a project the account does not own with a
/// delayed 429 that carries no detail, so a call without one is refused before it is sent.
fn require_project_id<'a>(
    lease: &'a GatewayLease,
    err_slot: &CallDetailSink,
) -> Result<&'a str, FailureKind> {
    let project = lease
        .account_context_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    project.ok_or_else(|| {
        record_call_detail(
            err_slot,
            format!(
                "Gemini account '{}' has no Code Assist project; sign in to Antigravity once with this Google account, then log in again here",
                lease.account_key
            ),
        );
        FailureKind::Rejected
    })
}

fn apply_gemini_headers(
    builder: reqwest::RequestBuilder,
    lease: &GatewayLease,
) -> reqwest::RequestBuilder {
    let has_ua = lease
        .extra_headers
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("user-agent"));
    let builder = apply_lease_headers(builder, lease);
    if has_ua {
        builder
    } else {
        builder.header("User-Agent", ANTIGRAVITY_USER_AGENT)
    }
}

fn normalize_tool_parameters(params: &Value) -> Value {
    if let Some(obj) = params.as_object() {
        let mut cloned = obj.clone();
        cloned.remove("$schema");
        cloned.remove("additionalProperties");
        if cloned.get("type").and_then(Value::as_str) == Some("object")
            && !cloned.contains_key("properties")
        {
            cloned.insert("properties".to_owned(), json!({}));
        }
        let mut schema = Value::Object(cloned);
        convert_nullable_types(&mut schema);
        return schema;
    }
    json!({
        "type": "object",
        "properties": {},
    })
}

/// Gemini's `type` holds one type, so `["T", "null"]` is sent as `T` with `nullable`.
fn convert_nullable_types(schema: &mut Value) {
    let Some(obj) = schema.as_object_mut() else {
        return;
    };
    let single_type = match obj.get("type").and_then(Value::as_array).map(Vec::as_slice) {
        Some([kind, null] | [null, kind]) if null == "null" => Some(kind.clone()),
        _ => None,
    };
    if let Some(kind) = single_type {
        obj.insert("type".to_owned(), kind);
        obj.insert("nullable".to_owned(), json!(true));
    }
    if let Some(properties) = obj.get_mut("properties").and_then(Value::as_object_mut) {
        properties.values_mut().for_each(convert_nullable_types);
    }
    if let Some(items) = obj.get_mut("items") {
        convert_nullable_types(items);
    }
}

fn is_gemini4_model(model: &str) -> bool {
    model.starts_with("gemini-4") || model.starts_with("gemini-helium")
}

/// Gemini 4 rejects a user turn that has a tool result but does not end with one.
fn move_function_responses_last(contents: &mut [Value]) {
    for content in contents {
        if let Some(parts) = content.get_mut("parts").and_then(Value::as_array_mut) {
            parts.sort_by_key(|part| part.get("functionResponse").is_some());
        }
    }
}

fn push_or_merge_parts(contents: &mut Vec<Value>, role: &str, mut parts: Vec<Value>) {
    if parts.is_empty() {
        return;
    }
    if let Some(last) = contents.last_mut()
        && last.get("role").and_then(Value::as_str) == Some(role)
        && let Some(arr) = last.get_mut("parts").and_then(Value::as_array_mut)
    {
        arr.append(&mut parts);
        return;
    }
    contents.push(json!({
        "role": role,
        "parts": parts,
    }));
}

fn build_gemini_envelope(
    lease: &GatewayLease,
    project: &str,
    config: &CallOptions,
    request: &LlmRequest,
    override_contents: Option<Vec<Value>>,
) -> Value {
    let mut system_texts: Vec<&str> = Vec::new();
    let mut contents: Vec<Value> = Vec::new();
    let mut tool_id_to_name: HashMap<String, String> = HashMap::new();

    for msg in &request.messages {
        match msg {
            ChatMessage::System { content } => {
                system_texts.push(content);
            }
            ChatMessage::User { content } => {
                push_or_merge_parts(&mut contents, "user", vec![json!({ "text": content })]);
            }
            ChatMessage::AssistantText { content } => {
                if !content.is_empty() {
                    push_or_merge_parts(&mut contents, "model", vec![json!({ "text": content })]);
                }
            }
            ChatMessage::AssistantToolCalls { calls } => {
                let mut parts = Vec::new();
                for c in calls {
                    let name = c.name.trim();
                    if name.is_empty() {
                        continue;
                    }
                    let call_id = if c.id.trim().is_empty() {
                        format!("call_{name}")
                    } else {
                        c.id.clone()
                    };
                    tool_id_to_name.insert(call_id.clone(), name.to_owned());
                    let args = match &c.arguments {
                        Value::Object(_) => c.arguments.clone(),
                        Value::String(raw) => serde_json::from_str::<Value>(raw)
                            .ok()
                            .filter(Value::is_object)
                            .unwrap_or_else(|| json!({})),
                        _ => json!({}),
                    };
                    let mut part = json!({
                        "functionCall": {
                            "id": call_id,
                            "name": name,
                            "args": args,
                        }
                    });
                    if let Some(signature) = &c.signature {
                        part["thoughtSignature"] = json!(signature);
                    }
                    parts.push(part);
                }
                push_or_merge_parts(&mut contents, "model", parts);
            }
            ChatMessage::ToolResult {
                tool_call_id,
                content,
            } => {
                let fn_name = tool_id_to_name
                    .get(tool_call_id)
                    .cloned()
                    .unwrap_or_else(|| tool_call_id.clone());
                let response_obj = serde_json::from_str::<Value>(content)
                    .ok()
                    .filter(Value::is_object)
                    .unwrap_or_else(|| json!({ "result": content }));
                push_or_merge_parts(
                    &mut contents,
                    "user",
                    vec![json!({
                        "functionResponse": {
                            "id": tool_call_id,
                            "name": fn_name,
                            "response": response_obj,
                        }
                    })],
                );
            }
        }
    }

    if let Some(custom_contents) = override_contents {
        contents = custom_contents;
    }
    if contents.is_empty() {
        contents.push(json!({
            "role": "user",
            "parts": [{ "text": "..." }],
        }));
    }

    let (model, thinking_level) =
        resolve_gemini_model_and_thinking(&config.model, config.reasoning_effort.as_deref());
    let gemini4 = is_gemini4_model(&model);
    if gemini4 {
        move_function_responses_last(&mut contents);
    }

    let session_id = session_id(&lease.account_key, &request.messages);
    let identity = envelope_identity(&session_id, &model, contents.len());
    let mut inner_req = json!({
        "sessionId": session_id,
        "contents": contents,
        "labels": identity.labels,
        "systemInstruction": system_instruction(system_texts.into_iter()),
    });

    let mut generation_config = serde_json::Map::new();
    if let Some(max_tokens) = config.max_tokens {
        generation_config.insert(
            "maxOutputTokens".to_owned(),
            json!(max_tokens.min(MAX_OUTPUT_TOKENS)),
        );
    }
    // Gemini 4 rejects sampling parameters.
    if let Some(pct) = config.temperature_percent.filter(|_| !gemini4) {
        generation_config.insert(
            "temperature".to_owned(),
            json!((f32::from(pct) / 100.0).clamp(0.0, 2.0)),
        );
    }
    if let Some(level) = thinking_level {
        generation_config.insert(
            "thinkingConfig".to_owned(),
            json!({
                "includeThoughts": level != "minimal",
                "thinkingLevel": level,
            }),
        );
    }
    if !generation_config.is_empty() {
        inner_req["generationConfig"] = Value::Object(generation_config);
    }

    if !request.tools.is_empty() {
        let declarations: Vec<Value> = request
            .tools
            .iter()
            .filter(|t| !t.name.trim().is_empty())
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "parameters": normalize_tool_parameters(&t.parameters),
                })
            })
            .collect();
        if !declarations.is_empty() {
            inner_req["tools"] = json!([{ "functionDeclarations": declarations }]);
            inner_req["toolConfig"] = json!({
                "functionCallingConfig": {
                    "mode": "VALIDATED"
                }
            });
        }
    }

    json!({
        "project": project,
        "model": model,
        "userAgent": "antigravity",
        "requestId": identity.request_id,
        "request": inner_req,
    })
}

/// Maps a non-success Cloud Code status. 403 is a project/eligibility rejection here, not an
/// expired token, so it must not trigger the OAuth refresh path.
fn gemini_wire_error(status: u16, retry_after_secs: Option<u64>) -> FailureKind {
    super::classify_gemini_status(status, retry_after_secs)
}

/// Wait before resending after `status`, or `None` when it is not worth resending. A 429 is never
/// resent here: the pool moves on to another account.
fn retry_delay(status: u16, retry_after_secs: Option<u64>, retry: u32) -> Option<Duration> {
    if retry > MAX_RETRIES || !matches!(status, 500 | 502 | 503) {
        return None;
    }
    match retry_after_secs.filter(|secs| *secs > 0) {
        Some(secs) if secs > MAX_RETRY_AFTER_SECS => None,
        Some(secs) => Some(RETRY_SECOND * secs as u32),
        None => Some(RETRY_SECOND * 2u32.pow(retry)),
    }
}

/// Sends the envelope, resending it after a transient failure. A refused prompt is sent once more
/// with the caller's system text in the first user turn.
async fn send_gemini_request(
    http: &reqwest::Client,
    endpoint_base: &str,
    action: &str,
    sse: bool,
    lease: &GatewayLease,
    body: &Value,
    err_slot: &CallDetailSink,
) -> Result<reqwest::Response, FailureKind> {
    let model = body.get("model").and_then(Value::as_str).unwrap_or("");
    let url = build_v1internal_url(endpoint_base, action, sse);
    let mut moved: Option<Value> = None;
    let mut retry = 0;
    loop {
        retry += 1;
        let mut req_builder = apply_gemini_headers(http.post(&url), lease);
        if sse {
            req_builder = req_builder.header("Accept", "text/event-stream");
        }
        let envelope = moved.as_ref().unwrap_or(body);
        let resp = match req_builder.json(envelope).send().await {
            Ok(resp) => resp,
            Err(e) => {
                record_call_detail(
                    err_slot,
                    format!(
                        "Gemini HTTP request failed on account '{}' (model '{}', timeout={}, connect={})",
                        lease.account_key,
                        model,
                        e.is_timeout(),
                        e.is_connect()
                    ),
                );
                tracing::warn!(
                    event = "llm_gateway_gemini_request_failed",
                    account_key = %lease.account_key,
                    model,
                    timeout = e.is_timeout(),
                    connect = e.is_connect(),
                    "Gemini gateway request could not be sent"
                );
                // A timeout already used up the caller's patience.
                if e.is_timeout() || retry > MAX_RETRIES {
                    return Err(FailureKind::Fatal);
                }
                tokio::time::sleep(RETRY_SECOND * 3).await;
                continue;
            }
        };
        let status = resp.status();
        if status.is_success() {
            return Ok(resp);
        }
        let code = status.as_u16();
        let retry_after = resp
            .headers()
            .get("retry-after")
            .and_then(|h| h.to_str().ok())
            .and_then(|s| s.trim().parse::<u64>().ok());
        let text = resp.text().await.unwrap_or_default();
        let prompt_refused = is_prompt_refusal(code, &text);
        let summary = summarize_error_body(&text);
        let hint = if prompt_refused {
            "; the prompt was refused, this is not the account's quota"
        } else {
            ""
        };
        record_call_detail(
            err_slot,
            format!(
                "Gemini HTTP {code} on account '{}' (model '{}'): {summary}{hint}",
                lease.account_key, model
            ),
        );
        tracing::warn!(
            event = "llm_gateway_gemini_upstream_rejected",
            account_key = %lease.account_key,
            model,
            status = code,
            retry,
            prompt_refused,
            detail = %summary,
            "Gemini gateway upstream rejected the request"
        );
        if prompt_refused {
            if moved.is_none() {
                moved = move_system_to_contents(body);
                if moved.is_some() {
                    continue;
                }
            }
            return Err(FailureKind::Rejected);
        }
        match retry_delay(code, retry_after, retry) {
            Some(delay) => tokio::time::sleep(delay).await,
            None => return Err(gemini_wire_error(code, retry_after)),
        }
    }
}

fn for_each_visible_part(val: &Value, mut on_part: impl FnMut(&Value)) {
    let response = val.get("response").unwrap_or(val);
    let Some(candidates) = response.get("candidates").and_then(Value::as_array) else {
        return;
    };
    for candidate in candidates {
        let Some(parts) = candidate
            .get("content")
            .and_then(|c| c.get("parts"))
            .and_then(Value::as_array)
        else {
            continue;
        };
        for part in parts {
            if part.get("thought").and_then(Value::as_bool) != Some(true) {
                on_part(part);
            }
        }
    }
}

fn emit_gemini_response_parts(
    val: &Value,
    tool_seq: &mut u64,
    tx: &mpsc::UnboundedSender<Result<LlmEvent, LlmError>>,
) {
    for_each_visible_part(val, |part| {
        if let Some(text) = part.get("text").and_then(Value::as_str)
            && !text.is_empty()
        {
            let _ = tx.send(Ok(LlmEvent::TextDelta(text.to_owned())));
        }
        if let Some(fc) = part.get("functionCall") {
            let name = fc.get("name").and_then(Value::as_str).unwrap_or("").trim();
            if !name.is_empty() {
                *tool_seq += 1;
                let id = fc
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("call_{name}_{tool_seq}"));
                let arguments = fc.get("args").cloned().unwrap_or_else(|| json!({}));
                let _ = tx.send(Ok(LlmEvent::ToolCall(ToolCall {
                    id,
                    name: name.to_owned(),
                    arguments,
                    signature: part
                        .get("thoughtSignature")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                })));
            }
        }
    });
}

fn parse_usage(value: &Value) -> Option<TokenUsage> {
    let metadata = value.get("usageMetadata").or_else(|| {
        value
            .get("response")
            .and_then(|response| response.get("usageMetadata"))
    })?;
    Some(TokenUsage {
        input_tokens: metadata.get("promptTokenCount")?.as_u64()?,
        output_tokens: metadata.get("candidatesTokenCount")?.as_u64()?,
        cached_input_tokens: metadata
            .get("cachedContentTokenCount")
            .and_then(Value::as_u64),
        reasoning_tokens: metadata.get("thoughtsTokenCount").and_then(Value::as_u64),
    })
}

pub(crate) async fn open_sse_stream(
    http: &reqwest::Client,
    endpoint_base: &str,
    lease: &GatewayLease,
    config: &CallOptions,
    request: &LlmRequest,
    err_slot: &CallDetailSink,
    strict_completion: bool,
) -> Result<LlmEventStream, FailureKind> {
    let project = require_project_id(lease, err_slot)?;
    let body = build_gemini_envelope(lease, project, config, request, None);
    let mut resp = send_gemini_request(
        http,
        endpoint_base,
        "streamGenerateContent",
        true,
        lease,
        &body,
        err_slot,
    )
    .await?;

    let (tx, mut rx) = mpsc::unbounded_channel::<Result<LlmEvent, LlmError>>();
    tokio::spawn(async move {
        let mut raw_buf: Vec<u8> = Vec::new();
        let mut tool_seq = 0u64;
        let mut usage = None;
        let mut activity = super::http::ActivityThrottle::new();

        let mut finished = false;
        loop {
            let Some(chunk) = super::http::next_chunk(&tx, &mut resp).await else {
                return;
            };
            let chunk_opt = match chunk {
                Ok(Some(c)) => Some(c),
                Ok(None) => None,
                Err(_) => {
                    let _ = tx.send(Err(LlmError::Failed));
                    return;
                }
            };
            let is_eof = chunk_opt.is_none();
            if let Some(chunk) = chunk_opt {
                raw_buf.extend_from_slice(&chunk);
            }

            while let Some(line) = drain_next_sse_line(&mut raw_buf) {
                if line.is_empty() {
                    continue;
                }
                activity.maybe_emit(&tx);
                if line.starts_with(':') || line.starts_with("event:") {
                    continue;
                }
                let Some(data) = line.strip_prefix("data:") else {
                    continue;
                };
                let payload = data.trim();
                if payload == "[DONE]" {
                    if let Some(usage) = usage.take() {
                        let _ = tx.send(Ok(LlmEvent::Usage(usage)));
                    }
                    let _ = tx.send(Ok(LlmEvent::Finished));
                    return;
                }
                if let Ok(val) = serde_json::from_str::<Value>(payload) {
                    if strict_completion && val.get("error").is_some_and(|error| !error.is_null()) {
                        let _ = tx.send(Err(LlmError::Failed));
                        return;
                    }
                    if let Some(parsed_usage) = parse_usage(&val) {
                        usage = Some(parsed_usage);
                    }
                    finished |= has_finish_reason(&val);
                    emit_gemini_response_parts(&val, &mut tool_seq, &tx);
                }
            }
            if is_eof {
                break;
            }
        }

        let trailing_str = String::from_utf8_lossy(&raw_buf);
        let trailing = trailing_str.trim();
        if let Some(data) = trailing.strip_prefix("data:") {
            let payload = data.trim();
            if payload != "[DONE]"
                && let Ok(val) = serde_json::from_str::<Value>(payload)
            {
                if let Some(parsed_usage) = parse_usage(&val) {
                    usage = Some(parsed_usage);
                }
                finished |= has_finish_reason(&val);
                emit_gemini_response_parts(&val, &mut tool_seq, &tx);
            }
        } else if trailing.starts_with('{')
            && let Ok(val) = serde_json::from_str::<Value>(trailing)
        {
            if let Some(parsed_usage) = parse_usage(&val) {
                usage = Some(parsed_usage);
            }
            finished |= has_finish_reason(&val);
            emit_gemini_response_parts(&val, &mut tool_seq, &tx);
        }

        if strict_completion && !finished {
            return;
        }
        if let Some(usage) = usage {
            let _ = tx.send(Ok(LlmEvent::Usage(usage)));
        }
        let _ = tx.send(Ok(LlmEvent::Finished));
    });

    Ok(Box::pin(poll_fn(move |cx| rx.poll_recv(cx))))
}

#[allow(clippy::too_many_arguments)] // Mirrors the other wire adapters' execute_vision signature.
pub(crate) async fn execute_vision(
    ctx: &super::WireCtx<'_>,
    prompt: &str,
    image_bytes: &[u8],
    mime_type: &str,
) -> Result<LlmOutput, FailureKind> {
    let http = ctx.http;
    let endpoint_base = ctx.endpoint;
    let lease = ctx.lease;
    let config = ctx.cfg;
    let err_slot = ctx.detail_sink;
    let vision_contents = vec![json!({
        "role": "user",
        "parts": [
            { "text": prompt },
            {
                "inlineData": {
                    "mimeType": mime_type,
                    "data": BASE64_STANDARD.encode(image_bytes),
                }
            }
        ]
    })];
    let dummy_req = LlmRequest::text_turn(prompt.to_owned());
    let project = require_project_id(lease, err_slot)?;
    let body = build_gemini_envelope(lease, project, config, &dummy_req, Some(vision_contents));
    let resp = send_gemini_request(
        http,
        endpoint_base,
        "generateContent",
        false,
        lease,
        &body,
        err_slot,
    )
    .await?;
    let val: Value = resp.json().await.map_err(|_| FailureKind::Fatal)?;
    let mut collected = String::new();
    for_each_visible_part(&val, |part| {
        if let Some(t) = part.get("text").and_then(Value::as_str) {
            collected.push_str(t);
        }
    });
    let trimmed = collected.trim().to_owned();
    if trimmed.is_empty() {
        return Err(FailureKind::Fatal);
    }
    Ok(LlmOutput::Text(trimmed))
}

fn has_finish_reason(value: &Value) -> bool {
    let response = value.get("response").unwrap_or(value);
    response
        .get("candidates")
        .and_then(Value::as_array)
        .is_some_and(|candidates| {
            candidates.iter().any(|candidate| {
                candidate
                    .get("finishReason")
                    .and_then(Value::as_str)
                    .is_some()
            })
        })
}

#[cfg(test)]
#[path = "gemini_tests.rs"]
mod tests;
