mod index_md;
mod ingest_state;
mod ingest_write;
mod lint;
mod log_schema;
mod refresh;

use crate::maintain::IngestSourceRequest;
use crate::{EmbeddingProvider, Wiki, WikiConfig, WriteTopicSource};
use serde_json::json;
use std::path::Path;
use std::sync::Arc;

pub(super) fn open(root: &Path) -> Wiki {
    Wiki::builder(WikiConfig::new(root)).open().unwrap()
}

pub(super) fn open_with(root: &Path, embedder: Arc<dyn EmbeddingProvider>) -> Wiki {
    Wiki::builder(WikiConfig::new(root))
        .embedder(embedder)
        .open()
        .unwrap()
}

pub(super) fn save_video(wiki: &Wiki, stem: &str, video_id: &str) {
    wiki.files()
        .write_topic_source(WriteTopicSource {
            topic_folder: "trading/smc".to_string(),
            file_stem: Some(stem.to_string()),
            title: format!("Video {stem}"),
            raw_body: format!("Transcript of {stem} with enough words."),
            body_heading: None,
            tags: vec![],
            extra_frontmatter: vec![("video_id".to_string(), json!(video_id))],
            header_bullets: vec![],
            preview_chars: None,
        })
        .unwrap();
}

pub(super) fn ingest(wiki: &Wiki, stem: &str, related_concepts: Vec<String>) {
    wiki.maintain()
        .ingest_source_to_wiki(IngestSourceRequest {
            source_rel_path: format!("trading/smc/{stem}.md"),
            target_wiki_path: None,
            raw_source_content: None,
            title: format!("Video {stem}"),
            one_line_summary: "Summary.".to_string(),
            wiki_markdown_body: "Body of the summary page.".to_string(),
            tags: vec![],
            related_entities: vec![],
            related_concepts,
        })
        .unwrap();
}
