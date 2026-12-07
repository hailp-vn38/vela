use super::parser::ExtractedLinkType;
use super::*;

#[test]
fn slugify_folds_vietnamese_and_kebab_cases() {
    assert_eq!(slugify("Đường đến Thành Công!", 36), "duong-den-thanh-cong");
    assert_eq!(slugify("  Hello,   World  ", 36), "hello-world");
}

#[test]
fn slugify_truncates_and_falls_back_to_untitled() {
    assert_eq!(slugify("abcdefghij", 4), "abcd");
    assert_eq!(slugify("!!!", 36), "untitled");
}

#[test]
fn fold_vietnamese_maps_diacritics_to_ascii() {
    let folded: String = "ĂâĐđếỵƯ".chars().map(fold_vietnamese).collect();
    assert_eq!(folded, "aaddeyu");
    assert_eq!(fold_vietnamese('z'), 'z');
}

#[test]
fn topic_folder_is_sanitised_to_two_slug_levels() {
    assert_eq!(
        sanitize_topic_folder("sources/Algo Trading/MQL5 DCA/extra"),
        "algo-trading/mql5-dca"
    );
    assert_eq!(sanitize_topic_folder("../.."), "general");
}

#[test]
fn parse_frontmatter_splits_yaml_and_body() {
    let parsed = parse_frontmatter("---\ntitle: Hello\ntags:\n  - a\n  - b\n---\n# Body\n");
    assert_eq!(
        parsed.raw_yaml.as_deref(),
        Some("title: Hello\ntags:\n  - a\n  - b")
    );
    assert_eq!(parsed.title.as_deref(), Some("Hello"));
    assert_eq!(parsed.tags, vec!["a", "b"]);
    assert_eq!(parsed.frontmatter_lines, 6);
    assert_eq!(parsed.body, "# Body");
}

#[test]
fn parse_frontmatter_without_block_keeps_whole_body() {
    let parsed = parse_frontmatter("# Just a page\n");
    assert!(parsed.raw_yaml.is_none());
    assert_eq!(parsed.body, "# Just a page\n");
    assert!(parse_frontmatter("---\nunclosed: yes\n").raw_yaml.is_none());
}

#[test]
fn markdown_document_collects_title_headings_and_wikilinks() {
    let doc = parse_markdown_document(
        "# Raft\n\nSee [[concepts/paxos#Phases|Paxos]] and ![[diagram.png]].\n`[[ignored]]`\n",
        "fallback",
    );
    assert_eq!(doc.title, "Raft");
    assert_eq!(doc.headings.len(), 1);
    let targets: Vec<_> = doc
        .links
        .iter()
        .map(|l| l.target_path_spec.as_str())
        .collect();
    assert_eq!(targets, vec!["concepts/paxos", "diagram.png"]);
    assert_eq!(doc.links[0].target_heading.as_deref(), Some("Phases"));
    assert_eq!(doc.links[0].display_alias.as_deref(), Some("Paxos"));
    assert_eq!(doc.links[1].link_type, ExtractedLinkType::Embed);
}

#[test]
fn strip_wikilink_targets_keeps_only_display_text() {
    assert_eq!(strip_wikilink_targets("a [[x/y|Why]] b"), "a Why b");
}

/// Copied from llm-wiki-rs `test_req1_qmd_smart_chunking_and_hybrid_search` (chunking part).
#[test]
fn chunker_does_not_split_inside_code_fence() {
    let sample_md = r#"# Section One
Introductory paragraph explaining the system architecture.

```rust
fn inside_code_block() {
    // # Fake Heading Inside Code Block
    let x = 10;
    let y = 20;
}
```

## Subsection Two
More detailed prose about Reciprocal Rank Fusion and BM25 ranking in SQLite FTS5.
"#;
    let chunks = smart_chunk_markdown(
        sample_md,
        "Chunking Test",
        0,
        &ChunkConfig {
            target_tokens: 25,
            overlap_ratio: 0.15,
            window_tokens: 10,
            chars_per_token: 4,
        },
    );
    assert!(!chunks.is_empty());
    let code_chunk = chunks
        .iter()
        .find(|c| c.chunk_text.contains("fn inside_code_block()"))
        .expect("code block missing");
    assert!(
        code_chunk
            .chunk_text
            .contains("# Fake Heading Inside Code Block")
    );
}
