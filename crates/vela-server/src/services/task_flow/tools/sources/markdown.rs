use orchestrator::{ToolContext, ToolError, ToolOutcome};
use serde_json::{Value, json};
use wiki::{Wiki, WriteTopicSource, slugify};

use super::super::host_new::{host_tool_err, host_tool_outcome};
use super::OnSourceSaved;
use super::guardrails::{normalize_and_validate_provenance, validate_source_content_safety};
use super::identity::{
    CONTENT_HASH_KEY, ContentTarget, ExistingReason, content_sha256, existing_source_tool_outcome,
    resolve_content_target, sanitize_topic_folder, scoped_path, source_docid,
};

pub(super) struct MarkdownSource<'a> {
    pub(super) topic: &'a str,
    pub(super) title: Option<&'a str>,
    pub(super) stem: Option<&'a str>,
    pub(super) tags: Vec<String>,
    pub(super) force: bool,
}

pub(super) fn stage_markdown(
    engine: &Wiki,
    on_source_saved: &OnSourceSaved,
    ctx: &ToolContext,
    args: &Value,
    source: MarkdownSource<'_>,
) -> Result<ToolOutcome, ToolError> {
    let MarkdownSource {
        topic: raw_topic,
        title: custom_title,
        stem: custom_stem,
        tags,
        force,
    } = source;
    let title = custom_title.ok_or_else(|| host_tool_err("INVALID_ARGUMENT", "Missing title"))?;
    let body = args
        .get("markdown_body")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            host_tool_err(
                "INVALID_ARGUMENT",
                "Missing markdown_body (or provide video_id / pdf_doc_index / pdf_path)",
            )
        })?;

    let provenance =
        normalize_and_validate_provenance(args.get("provenance").and_then(Value::as_str))?;
    validate_source_content_safety(title, body)?;

    let topic_folder = sanitize_topic_folder(raw_topic);
    let file_stem = custom_stem
        .map(|s| slugify(s, 64))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| slugify(title, 64));

    let target_hint = args
        .get("target_hint")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let conflict_with = args
        .get("conflict_with")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let open_questions: Vec<String> = args
        .get("open_questions")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let content_hash = content_sha256(body);
    let (topic_folder, file_stem) =
        match resolve_content_target(engine, topic_folder, file_stem, &content_hash, force)? {
            ContentTarget::Existing(found) => {
                return Ok(existing_source_tool_outcome(
                    ctx,
                    &found,
                    ExistingReason::SameIdentity,
                ));
            }
            ContentTarget::Write { topic_folder, stem } => (topic_folder, stem),
        };

    let mut extra_frontmatter = vec![
        (
            CONTENT_HASH_KEY.to_string(),
            Value::String(content_hash.clone()),
        ),
        (
            "provenance".to_string(),
            Value::String(provenance.to_string()),
        ),
        (
            "origin".to_string(),
            Value::String("daily-flow-staged".to_string()),
        ),
    ];
    let mut header_bullets = vec![("Provenance".to_string(), format!("`{provenance}`"))];

    if let Some(ref hint) = target_hint {
        extra_frontmatter.push(("target_hint".to_string(), Value::String(hint.clone())));
        header_bullets.push(("Target Wiki Hint".to_string(), hint.clone()));
    }
    if let Some(ref conflict) = conflict_with {
        extra_frontmatter.push(("conflict_with".to_string(), Value::String(conflict.clone())));
        header_bullets.push((
            "Conflict / Non-Destructive Merge Target".to_string(),
            conflict.clone(),
        ));
    }

    let mut final_body = body.trim_end().to_string();
    if conflict_with.is_some() || !open_questions.is_empty() {
        final_body.push_str("\n\n## Mâu thuẫn & Câu hỏi mở (Conflict & Open Questions)\n\n");
        final_body.push_str("> [!WARNING] Contradiction / Caveat\n");
        if let Some(ref conflict) = conflict_with {
            final_body.push_str(&format!(
                    "> - **Mâu thuẫn với trang hiện có (`{conflict}`)**: Khi biên dịch sang `wiki/`, giữ nguyên cả quan điểm cũ lẫn phát hiện mới từ nguồn này thay vì ghi đè.\n"
                ));
        }
        for q in &open_questions {
            final_body.push_str(&format!("> - **Câu hỏi mở (Chưa xác minh)**: {q}\n"));
        }
    }

    ctx.progress(&format!(
        "Staging source into sources/{topic_folder}/{file_stem}.md (provenance={provenance})..."
    ));

    let written = engine
        .files()
        .write_topic_source(WriteTopicSource {
            topic_folder,
            file_stem: Some(file_stem),
            title: title.to_string(),
            tags,
            extra_frontmatter,
            header_bullets,
            body_heading: None,
            raw_body: final_body,
            preview_chars: Some(500),
        })
        .map_err(|e| host_tool_err("WRITE_SOURCE_ERROR", e.to_string()))?;

    on_source_saved(&written.path);

    Ok(host_tool_outcome(
        ctx,
        written.agent_output,
        json!({
            "source_rel_path": scoped_path(&written.path),
            "vault_rel_path": written.path,
            "docid": source_docid(&written.path),
            "provenance": provenance,
            "target_hint": target_hint,
            "conflict_with": conflict_with,
            "open_questions_count": open_questions.len(),
            "autoflow_triggered": true,
        }),
    ))
}
