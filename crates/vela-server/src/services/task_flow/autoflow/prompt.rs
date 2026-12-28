//! Prompts of the auto-flow Tasks. They are product prompts, so they live with the server; the
//! receiver is the working agent itself (`wiki_ingestor`, `wiki_reviewer`,
//! `wiki_curator`), not a dispatcher.

use ::wiki::{BrokenLinkItem, IncompleteIngestItem};
use orchestrator::{CreateTask, TaskSource};

use super::attempts::dedupe_key;
use super::review::REVIEWER_AGENT;
use crate::database::wiki_reviews::{Finding, WikiReview};

const INGEST: &str = include_str!("../../../../prompts/autoflow_ingest.md");
const REVIEW: &str = include_str!("../../../../prompts/autoflow_review.md");
const REPAIR: &str = include_str!("../../../../prompts/autoflow_repair.md");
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

fn findings(items: &[Finding]) -> String {
    items
        .iter()
        .map(|item| {
            format!(
                "- `{}` ở `{}`: {} Trích dẫn: \"{}\"",
                item.kind.as_str(),
                item.page,
                item.detail.trim(),
                item.quote.trim()
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn for_source(template: &str, path: &str) -> String {
    template
        .replace("{{source_path}}", path)
        .replace("{{source_rel_path}}", path.trim_start_matches("sources/"))
}

/// Request of the Task that reviews an ingested source. After a repair it also lists what the
/// last review found.
pub(super) fn review_request(review: &WikiReview) -> CreateTask {
    let path = &review.source_rel_path;
    let previous = if review.findings.is_empty() {
        String::new()
    } else {
        format!(
            "\nLần review trước báo các lỗi sau và đã có một lượt sửa. Kiểm tra lại từng lỗi, rồi vẫn đối chiếu toàn bộ source:\n{}\n",
            findings(&review.findings)
        )
    };
    let prompt = for_source(REVIEW, path).replace("{{previous}}", &previous);
    let mut request = CreateTask::new(format!("Auto-Flow: review {path}"), prompt);
    request.root_agent = Some(REVIEWER_AGENT.to_owned());
    request.source = TaskSource::Autoflow;
    request.dedupe_key = Some(format!("review:{path}"));
    request.references = vec![path.clone()];
    request
}

/// Request of the Task that corrects what the review found. It has its own `dedupe_key`, so it
/// does not count as an ingest attempt.
pub(super) fn repair_request(review: &WikiReview) -> CreateTask {
    let path = &review.source_rel_path;
    let prompt = for_source(REPAIR, path).replace("{{findings}}", &findings(&review.findings));
    let mut request = CreateTask::new(format!("Auto-Flow: repair {path}"), prompt);
    request.root_agent = Some("wiki_ingestor".to_owned());
    request.source = TaskSource::Autoflow;
    request.dedupe_key = Some(format!("repair:{path}"));
    request.references = vec![path.clone()];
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
