use ::wiki::{IngestState, SourceEntry, WikiStatus};

use super::recent_same_topic;
use crate::services::task_flow::autoflow::RECENT_INGESTED_CONTEXT;

fn state(entries: &[(&str, i64)]) -> IngestState {
    IngestState {
        pending: Vec::new(),
        ingested_sources: entries
            .iter()
            .map(|(path, modified_ms)| SourceEntry {
                path: (*path).to_owned(),
                modified_ms: *modified_ms,
            })
            .collect(),
        unsynthesized_topics: Vec::new(),
        status: WikiStatus {
            sources: 0,
            pages: 0,
        },
    }
}

#[test]
fn recent_sources_are_the_same_topic_newest_first() {
    let state = state(&[
        ("sources/a/t/old.md", 1),
        ("sources/a/t/new.md", 3),
        ("sources/a/other/x.md", 9),
        ("sources/b/t/y.md", 9),
        ("sources/a/t/mid.md", 2),
    ]);
    assert_eq!(
        recent_same_topic(&state, "sources/a/t/target.md"),
        [
            "sources/a/t/new.md",
            "sources/a/t/mid.md",
            "sources/a/t/old.md"
        ]
    );
}

#[test]
fn recent_sources_are_capped() {
    let entries: Vec<(String, i64)> = (0..RECENT_INGESTED_CONTEXT + 5)
        .map(|n| (format!("sources/a/t/{n:02}.md"), n as i64))
        .collect();
    let refs: Vec<(&str, i64)> = entries.iter().map(|(p, m)| (p.as_str(), *m)).collect();
    let recent = recent_same_topic(&state(&refs), "sources/a/t/target.md");
    assert_eq!(recent.len(), RECENT_INGESTED_CONTEXT);
    assert_eq!(recent[0], "sources/a/t/14.md");
}
