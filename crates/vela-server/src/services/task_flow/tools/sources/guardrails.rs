use super::super::host_new::host_tool_err;
use orchestrator::ToolError;

const MIN_SOURCE_SUBSTANCE_CHARS: usize = 20;

const SECRET_MARKERS: &[&str] = &[
    "-----BEGIN PRIVATE KEY-----",
    "-----BEGIN RSA PRIVATE KEY-----",
    "-----BEGIN OPENSSH PRIVATE KEY-----",
    "-----BEGIN EC PRIVATE KEY-----",
    "sk-ant-api",
    "sk-proj-",
    "ghp_",
    "github_pat_",
    "AIzaSy",
];

const INJECTION_MARKERS: &[&str] = &[
    "ignore all previous instructions",
    "ignore previous instructions",
    "disregard system prompt",
    "disregard all prior instructions",
    "<|im_start|>system",
    "[inst] <<sys>>",
];

pub(super) fn validate_source_content_safety(title: &str, body: &str) -> Result<(), ToolError> {
    let non_ws_chars = body.chars().filter(|c| !c.is_whitespace()).count();
    if non_ws_chars < MIN_SOURCE_SUBSTANCE_CHARS {
        return Err(host_tool_err(
            "INSUFFICIENT_SUBSTANCE",
            format!(
                "markdown_body is too short ({non_ws_chars} non-whitespace chars; minimum is {MIN_SOURCE_SUBSTANCE_CHARS})"
            ),
        ));
    }

    let combined = format!("{title}\n{body}");
    for marker in SECRET_MARKERS {
        if combined.contains(marker) {
            return Err(host_tool_err(
                "CONTENT_POLICY_BLOCKED",
                format!("Source content rejected: detected secret/credential pattern '{marker}'"),
            ));
        }
    }

    let lowered = combined.to_ascii_lowercase();
    for marker in INJECTION_MARKERS {
        if lowered.contains(marker) {
            return Err(host_tool_err(
                "CONTENT_POLICY_BLOCKED",
                format!("Source content rejected: detected prompt-injection directive '{marker}'"),
            ));
        }
    }

    Ok(())
}

pub(super) fn normalize_and_validate_provenance(
    raw: Option<&str>,
) -> Result<&'static str, ToolError> {
    let val = raw.map(str::trim).filter(|s| !s.is_empty());
    match val {
        None => Ok("verified_synthesis"),
        Some(p) => {
            let lower = p.to_ascii_lowercase();
            match lower.as_str() {
                "user" => Ok("user"),
                "source" => Ok("source"),
                "verified_synthesis" | "verified" | "mixed" => Ok("verified_synthesis"),
                "assistant" | "assistant_only" | "unverified" => Err(host_tool_err(
                    "PROVENANCE_BLOCKED",
                    "Cannot stage assistant-only unverified speculation into `sources/`. Confirm claims with the user, ground them in an external source, or pass unresolved items via `open_questions` with `provenance=\"verified_synthesis\"`.",
                )),
                _ => Err(host_tool_err(
                    "INVALID_ARGUMENT",
                    format!(
                        "Invalid provenance '{p}': expected 'user', 'source', 'verified_synthesis', or 'assistant'"
                    ),
                )),
            }
        }
    }
}
