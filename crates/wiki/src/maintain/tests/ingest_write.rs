use super::open;
use crate::maintain::{FileSynthesisRequest, IngestSourceRequest};
use tempfile::TempDir;

#[test]
fn ingest_saves_raw_source_and_keeps_file_name_and_earlier_sources() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    let request = |source: &str| IngestSourceRequest {
        source_rel_path: source.to_string(),
        target_wiki_path: Some("sources/docs/flow/lib.md".to_string()),
        raw_source_content: Some("# Raw\nText.".to_string()),
        title: "Flow Lib".to_string(),
        one_line_summary: "Flow summary".to_string(),
        wiki_markdown_body: "Uses [[rust]].".to_string(),
        tags: vec!["#graph".to_string()],
        related_entities: vec![],
        related_concepts: vec![],
    };
    let first = wiki
        .maintain()
        .ingest_source_to_wiki(request("docs/flow/lib.md"))
        .unwrap();
    assert_eq!(first.wiki_rel_path, "wiki/sources/docs/flow/lib.md");
    wiki.maintain()
        .ingest_source_to_wiki(request("docs/flow/changelog.md"))
        .unwrap();

    let page = wiki.files().read("wiki/sources/docs/flow/lib.md").unwrap();
    assert!(page.content.contains("[[sources/docs/flow/lib.md|lib.md]]"));
    assert!(
        page.content
            .contains("[[sources/docs/flow/changelog.md|changelog.md]]")
    );
    assert!(page.content.contains("source_count: 2"));
    let logs = wiki.maintain().recent_logs(1).unwrap();
    assert_eq!(logs[0].action, "ingest");
}

#[test]
fn ingest_of_a_missing_source_is_not_found() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    let result = wiki.maintain().ingest_source_to_wiki(IngestSourceRequest {
        source_rel_path: "nope.md".to_string(),
        target_wiki_path: None,
        raw_source_content: None,
        title: "t".into(),
        one_line_summary: "s".into(),
        wiki_markdown_body: "b".into(),
        tags: vec![],
        related_entities: vec![],
        related_concepts: vec![],
    });
    assert!(matches!(result, Err(crate::WikiError::NotFound(_))));
}

#[test]
fn blank_raw_source_content_keeps_existing_source() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    wiki.files()
        .write("sources/notes/keep.md", "# Keep\nOriginal.", None)
        .unwrap();
    wiki.maintain()
        .ingest_source_to_wiki(IngestSourceRequest {
            source_rel_path: "notes/keep.md".to_string(),
            target_wiki_path: None,
            raw_source_content: Some("  \n".to_string()),
            title: "Keep".into(),
            one_line_summary: "s".into(),
            wiki_markdown_body: "b".into(),
            tags: vec![],
            related_entities: vec![],
            related_concepts: vec![],
        })
        .unwrap();
    let source = wiki.files().read("sources/notes/keep.md").unwrap();
    assert_eq!(source.content, "# Keep\nOriginal.");
}

#[test]
fn file_blocks_are_written_and_unsafe_ones_rejected() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    let output = "intro\n---FILE: wiki/entities/rust.md---\n# Rust\n```\n---END FILE---\n```\n---END FILE---\n---FILE: wiki/../evil.md---\nx\n---END FILE---\n---FILE: wiki/index.md---\nignored\n---END FILE---\n---FILE: wiki/concepts/cut.md---\nnever closed";
    let (parsed, written) = wiki
        .maintain()
        .apply_ingest_file_blocks("sources/a.md", output)
        .unwrap();
    assert_eq!(written, ["wiki/entities/rust.md"]);
    assert_eq!(parsed.truncated_paths, ["wiki/concepts/cut.md"]);
    assert_eq!(parsed.warnings.len(), 2);
    let page = wiki.files().read("wiki/entities/rust.md").unwrap();
    assert!(page.content.contains("---END FILE---"), "{}", page.content);
    assert!(!dir.path().join("evil.md").exists());
}

#[test]
fn synthesis_is_filed_under_syntheses_and_logged() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    let path = wiki
        .maintain()
        .file_query_synthesis(FileSynthesisRequest {
            rel_path: "rag-vs-wiki".to_string(),
            query: "RAG or wiki?".to_string(),
            title: "RAG vs Wiki".to_string(),
            one_line_summary: "Compared".to_string(),
            markdown_body: "Body.".to_string(),
            tags: vec![],
        })
        .unwrap();
    assert_eq!(path, "wiki/syntheses/rag-vs-wiki.md");
    let index = wiki.files().read("wiki/index.md").unwrap().content;
    assert!(index.contains("## Syntheses"));
    assert!(index.contains("Compared"));
    assert_eq!(wiki.maintain().recent_logs(1).unwrap()[0].action, "query");
}
