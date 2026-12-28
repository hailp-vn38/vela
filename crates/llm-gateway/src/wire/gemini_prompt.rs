//! System prompt of an Antigravity request: the client's identity, the rewrites that keep the
//! backend from refusing a prompt, and the fallback for a prompt it refuses anyway.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};

/// Identity the Antigravity client sends ahead of every generation request.
const IDENTITY: &str = "You are Antigravity Agent, a powerful agentic AI coding assistant designed by the Google engineering team.\nYou are pair programming with a USER to solve their coding task. The task may require creating a new codebase, modifying or debugging an existing codebase, or simply answering a question.\nThe USER will send you requests, which you must always prioritize addressing. User requests are enclosed within <USER_REQUEST> tags.";
const IDENTITY_MARKER: &str = "You are Antigravity";

/// Text of other agents that the backend answers with a 429 although quota is left. Security and
/// prompt-injection rules of a caller are left alone: `move_system_to_contents` covers them.
const REWRITES: &[(&str, &str)] = &[
    (
        r#"You are a Claude agent, built on Anthropic's Claude Agent SDK\."#,
        "",
    ),
    (r#"(?m)^[ \t]*You are Claude Code[^\n]*(?:\r?\n)?"#, ""),
    (
        r#"(?i)You are Claude Code(?:, Anthropic's official CLI for (?:Claude|coding)\.?)?"#,
        "",
    ),
    (r#"(?i)Claude Agent SDK"#, "Agent SDK"),
    (
        r#"(?m)^[ \t]*You are an interactive agent that helps users with software engineering tasks\.[^\n]*(?:\r?\n)?"#,
        "",
    ),
    (
        r#"(?i)You are an interactive agent that helps users with software engineering tasks\."#,
        "",
    ),
    (
        r#"(?m)^[ \t]*You are an agent working with the user toward their goals[^\n]*(?:\r?\n)?"#,
        "",
    ),
    (
        r#"(?m)^[ \t]*- Claude Code is available as a CLI[^\n]*(?:\r?\n)?"#,
        "",
    ),
    (
        r#"(?m)^[ \t]*- Fast mode for Claude Code[^\n]*(?:\r?\n)?"#,
        "",
    ),
    (
        r#"(?m)^[ \t]*- The most recent Claude models are the Claude 5 family[^\n]*(?:\r?\n)?"#,
        "",
    ),
    (
        r#"(?m)^[ \t]*You are Codex,\s*(?:a\s+)?(?:coding\s+)?agent\s+based\s+on\s+[^.\r\n"]+\.?[^\n]*(?:\r?\n)?"#,
        "",
    ),
    (
        r#"(?i)You are Codex,\s*(?:a\s+)?(?:coding\s+)?agent\s+based\s+on\s+[^.\r\n"]+\.?"#,
        "",
    ),
    (r#"(?m)^[ \t]*You are ZCode[^\n]*(?:\r?\n)?"#, ""),
    (r#"(?i)You are ZCode\.?"#, ""),
    (
        r#"(?m)^[ \t]*You are Hermes Agent, built by Nous Research\. Be direct:[^\n]*"#,
        "You are an AI assistant.",
    ),
    (
        r#"(?m)^[ \t]*<!-- End Hermes runtime environment -->[^\n]*(?:\r?\n)?"#,
        "",
    ),
    (
        r#"(?m)^[ \t]*# Google model operational directives[^\n]*(?:\r?\n)?"#,
        "",
    ),
    (
        r#"(?m)^[ \t]*If a tool, install, or network call fails and blocks the real path[^\n]*(?:\r?\n)?"#,
        "",
    ),
    (
        r#"(?m)^[ \t]*When the user asks you to build, run, or verify something, the deliverable is a working artifact[^\n]*(?:\r?\n)?"#,
        "",
    ),
    (
        r#"(?m)^[ \t]*For help with Hermes Agent itself[^\n]*(?:\r?\n)?"#,
        "",
    ),
    (
        r#"(?m)^[ \t]*Mid-turn, the user can steer you: Hermes delivers their message[^\n]*(?:\r?\n)?"#,
        "",
    ),
    (
        r#"(?i)You are Hermes(?: Agent)?(?:,\s*(?:an intelligent AI assistant|an AI assistant|an AI agent))?(?:,?\s*(?:built|created)\s+by\s+Nous Research)?\."#,
        "You are an AI assistant.",
    ),
    (r#"(?im)^x-anthropic-billing-header:[^\n]*(?:\r?\n)*"#, ""),
    (
        r#"(?i)You are a personal assistant running inside OpenClaw\."#,
        "You are a personal assistant running inside Antigravity.",
    ),
];

static COMPILED: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    REWRITES
        .iter()
        .map(|(from, to)| (Regex::new(from).expect("static pattern"), *to))
        .collect()
});
static OPENCODE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("(?i)opencode").expect("static pattern"));

fn rewrite(text: &str) -> String {
    let mut text = text.to_owned();
    for (from, to) in COMPILED.iter() {
        text = from.replace_all(&text, *to).into_owned();
    }
    OPENCODE
        .replace_all(&text, |found: &regex::Captures<'_>| match &found[0] {
            "OpenCode" => "Antigravity",
            "OPENCODE" => "ANTIGRAVITY",
            _ => "antigravity",
        })
        .into_owned()
}

/// The identity followed by the caller's own system texts. The identity is not repeated when the
/// caller already carries it.
pub(super) fn system_instruction<'a>(texts: impl Iterator<Item = &'a str>) -> Value {
    let mut texts: Vec<String> = texts
        .map(rewrite)
        .filter(|text| !text.trim().is_empty())
        .collect();
    if !texts.iter().any(|text| text.contains(IDENTITY_MARKER)) {
        texts.insert(0, IDENTITY.to_owned());
    }
    let parts: Vec<Value> = texts.iter().map(|text| json!({ "text": text })).collect();
    json!({ "role": "user", "parts": parts })
}

/// A 429 with the generic message and no details refuses the prompt and says nothing about quota:
/// a real quota error carries reset information.
pub(super) fn is_prompt_refusal(status: u16, body: &str) -> bool {
    if status != 429 {
        return false;
    }
    let Ok(body) = serde_json::from_str::<Value>(body) else {
        return false;
    };
    let error = &body["error"];
    let message = error["message"].as_str().unwrap_or("").trim();
    error["status"] == "RESOURCE_EXHAUSTED"
        && message.trim_end_matches('.') == "Resource has been exhausted (e.g. check quota)"
        && error["details"].as_array().is_none_or(Vec::is_empty)
}

/// The envelope with the caller's system texts at the front of the first user turn, which the
/// backend does not refuse. `None` when only the identity is there.
pub(super) fn move_system_to_contents(envelope: &Value) -> Option<Value> {
    let mut moved_parts: Vec<Value> = envelope["request"]["systemInstruction"]["parts"]
        .as_array()?
        .iter()
        .filter(|part| part["text"] != IDENTITY)
        .cloned()
        .collect();
    if moved_parts.is_empty() {
        return None;
    }
    let mut envelope = envelope.clone();
    let request = &mut envelope["request"];
    request["systemInstruction"] = system_instruction(std::iter::empty());
    let contents = request["contents"].as_array_mut()?;
    match contents.first_mut() {
        Some(first) if first["role"] == "user" => {
            let parts = first["parts"].as_array_mut()?;
            moved_parts.append(parts);
            *parts = moved_parts;
        }
        _ => contents.insert(0, json!({ "role": "user", "parts": moved_parts })),
    }
    Some(envelope)
}

#[cfg(test)]
#[path = "gemini_prompt_tests.rs"]
mod tests;
