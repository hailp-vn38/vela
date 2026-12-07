//! Prompts of the auto-flow Tasks. They are product prompts, so they live with the server; the
//! receiver is the working agent itself (`wiki_ingestor`, `wiki_curator`), not a dispatcher.

use ::wiki::{BrokenLinkItem, IncompleteIngestItem};
use orchestrator::{CreateTask, TaskSource};

use super::attempts::dedupe_key;

const INGEST: &str = include_str!("../../../../prompts/autoflow_ingest.md");
const SYNTHESIS: &str = include_str!("../../../../prompts/autoflow_synthesis.md");

/// Prompt of the Task that ingests `path` (`sources/...`). `partial` is set when an unfinished
/// summary page exists; `recent_same_topic` lists sources of the same topic ingested before.
fn ingest(
    path: &str,
    partial: Option<&IncompleteIngestItem>,
    recent_same_topic: &[String],
) -> String {
    let note = partial.map(partial_note).unwrap_or_default();
    let recent = if recent_same_topic.is_empty() {
        String::new()
    } else {
        let list = recent_same_topic
            .iter()
            .map(|path| format!("  - `{}`", path.trim_start_matches("sources/")))
            .collect::<Vec<_>>()
            .join("\n");
        format!(
            "- Source cùng chủ đề đã ingest gần đây (dùng lại slug entity/concept của chúng, link hai chiều):\n{list}\n"
        )
    };
    INGEST
        .replace("{{source_path}}", path)
        .replace("{{source_rel_path}}", path.trim_start_matches("sources/"))
        .replace("{{note}}", &note)
        .replace("{{recent}}", &recent)
}

fn partial_note(item: &IncompleteIngestItem) -> String {
    if item.source_updated {
        format!(
            "- Nguồn đã được cập nhật: ingest lại và gộp vào `{}`, giữ nguyên các nội dung cũ còn đúng.\n",
            item.wiki_rel_path
        )
    } else {
        let missing = item
            .missing_targets
            .iter()
            .map(|target| format!("`{target}`"))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "- Ingest dở: đã có `{}` nhưng còn thiếu {missing}. Chỉ tạo các trang còn thiếu, không ingest lại từ đầu.\n",
            item.wiki_rel_path
        )
    }
}

/// Prompt of the Task that synthesises topics and repairs lint findings.
fn synthesis(
    unsynthesized_topics: &[String],
    broken_links: &[BrokenLinkItem],
    orphans: &[String],
) -> String {
    let broken = broken_links
        .iter()
        .map(|link| {
            format!(
                "{}:{} -> {}",
                link.source_rel_path, link.line_number, link.raw_target
            )
        })
        .collect::<Vec<_>>();
    SYNTHESIS
        .replace("{{topics}}", &list_or_none(unsynthesized_topics))
        .replace("{{broken_links}}", &list_or_none(&broken))
        .replace("{{orphans}}", &list_or_none(orphans))
}

fn list_or_none(items: &[String]) -> String {
    if items.is_empty() {
        "không có".to_owned()
    } else {
        items
            .iter()
            .map(|item| format!("`{item}`"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Request of the Task that ingests `path`, sharing the `dedupe_key` of every ingest of it.
pub(crate) fn ingest_request(
    path: &str,
    partial: Option<&IncompleteIngestItem>,
    recent_same_topic: &[String],
) -> CreateTask {
    let mut request = CreateTask::new(
        format!("Auto-Flow: ingest {path}"),
        ingest(path, partial, recent_same_topic),
    );
    request.root_agent = Some("wiki_ingestor".to_owned());
    request.source = TaskSource::Autoflow;
    request.dedupe_key = Some(dedupe_key(path));
    request.references = vec![path.to_owned()];
    request
}

pub(super) fn synthesis_request(
    unsynthesized_topics: &[String],
    broken_links: &[BrokenLinkItem],
    orphans: &[String],
) -> CreateTask {
    let mut request = CreateTask::new(
        "Auto-Flow: synthesis and lint",
        synthesis(unsynthesized_topics, broken_links, orphans),
    );
    request.root_agent = Some("wiki_curator".to_owned());
    request.source = TaskSource::Autoflow;
    request.dedupe_key = Some(super::attempts::SYNTHESIS_DEDUPE_KEY.to_owned());
    request
}
