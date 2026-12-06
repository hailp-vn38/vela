use crate::{Wiki, WikiConfig};
use std::path::Path;
use tempfile::TempDir;

fn open(root: &Path) -> Wiki {
    Wiki::builder(WikiConfig::new(root)).open().unwrap()
}

fn seeded(root: &Path) -> Wiki {
    let wiki = open(root);
    let files = wiki.files();
    files
        .write(
            "wiki/entities/rust.md",
            "---\ntitle: \"Rust\"\ncategory: \"entity\"\naliases:\n  - \"RustLang\"\n---\n\n# Rust\n\nSystems language used with [[bm25-search|BM25]].",
            None,
        )
        .unwrap();
    files
        .write(
            "wiki/concepts/bm25-search.md",
            "---\ntitle: \"BM25 Search\"\ncategory: \"concept\"\n---\n\n# BM25\n\nImplemented in [[rust#Memory Safety|Rust]] and [[missing-concept]].",
            None,
        )
        .unwrap();
    files
        .write("sources/docs/lib.md", "# Raw lib\n", None)
        .unwrap();
    files
        .write(
            "wiki/sources/docs/lib.md",
            "---\ntitle: \"Lib\"\ncategory: \"source_summary\"\nsource_file: \"[[sources/docs/lib.md|lib.md]]\"\n---\n\nUses [[RustLang]] and [[bm25-search]].",
            None,
        )
        .unwrap();
    wiki
}

#[test]
fn alias_resolves_and_backlinks_include_the_raw_source() {
    let dir = TempDir::new().unwrap();
    let wiki = seeded(dir.path());
    let graph = wiki.graph();

    let resolved = graph
        .resolve_wikilink("[[RustLang]]", Some("wiki/sources/docs/lib.md"))
        .unwrap();
    assert_eq!(resolved.as_deref(), Some("wiki/entities/rust.md"));

    let backlinks = graph.backlinks("wiki/entities/rust.md").unwrap();
    let from: Vec<&str> = backlinks
        .iter()
        .map(|e| e.source_rel_path.as_str())
        .collect();
    assert!(from.contains(&"wiki/concepts/bm25-search.md"));
    assert!(from.contains(&"wiki/sources/docs/lib.md"));

    let raw = graph.backlinks("sources/docs/lib.md").unwrap();
    assert!(
        raw.iter()
            .any(|e| e.source_rel_path == "wiki/sources/docs/lib.md")
    );
}

#[test]
fn outgoing_lists_links_with_resolution() {
    let dir = TempDir::new().unwrap();
    let wiki = seeded(dir.path());
    let outgoing = wiki
        .graph()
        .outgoing("wiki/concepts/bm25-search.md")
        .unwrap();
    let rust = outgoing
        .iter()
        .find(|e| e.target_path_spec == "rust")
        .unwrap();
    assert_eq!(
        rust.resolved_rel_path.as_deref(),
        Some("wiki/entities/rust.md")
    );
    assert_eq!(rust.target_heading.as_deref(), Some("Memory Safety"));
    let missing = outgoing
        .iter()
        .find(|e| e.target_path_spec == "missing-concept")
        .unwrap();
    assert_eq!(missing.resolved_rel_path, None);
}

#[test]
fn data_reports_unresolved_targets_and_degrees() {
    let dir = TempDir::new().unwrap();
    let wiki = seeded(dir.path());
    let data = wiki.graph().data(None).unwrap();
    assert!(
        data.unresolved_targets
            .contains(&"missing-concept".to_string())
    );
    let rust = data
        .nodes
        .iter()
        .find(|n| n.rel_path == "wiki/entities/rust.md")
        .unwrap();
    assert_eq!(rust.inbound_degree, 2);
    assert_eq!(rust.label, "rust");
}

#[test]
fn orphans_are_unlinked_pages_except_system_pages() {
    let dir = TempDir::new().unwrap();
    let wiki = seeded(dir.path());
    wiki.files()
        .write("wiki/concepts/lonely.md", "# Lonely\n", None)
        .unwrap();
    let orphans = wiki.graph().orphans().unwrap();
    assert!(orphans.contains(&"wiki/concepts/lonely.md".to_string()));
    assert!(!orphans.contains(&"wiki/entities/rust.md".to_string()));
    assert!(!orphans.contains(&"wiki/index.md".to_string()));
}

#[test]
fn data_with_focus_keeps_only_the_neighbourhood() {
    let dir = TempDir::new().unwrap();
    let wiki = seeded(dir.path());
    wiki.files()
        .write("wiki/concepts/lonely.md", "# Lonely\n", None)
        .unwrap();
    let data = wiki.graph().data(Some("wiki/entities/rust.md")).unwrap();
    let paths: Vec<&str> = data.nodes.iter().map(|n| n.rel_path.as_str()).collect();
    assert!(paths.contains(&"wiki/entities/rust.md"));
    assert!(paths.contains(&"wiki/concepts/bm25-search.md"));
    assert!(!paths.contains(&"wiki/concepts/lonely.md"));
}
