use super::{ingest, open, save_video};
use tempfile::TempDir;

#[test]
fn lint_reports_uningested_sources_orphans_and_unlinked_mentions() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    let files = wiki.files();
    files
        .write(
            "sources/external/nested/paper.md",
            "# External Paper\nDiscusses [[sqlite]].",
            None,
        )
        .unwrap();
    files
        .write(
            "wiki/entities/sqlite.md",
            "---\ntitle: \"SQLite\"\ncategory: \"entity\"\n---\n\n# SQLite\nEmbedded database.",
            None,
        )
        .unwrap();
    files
        .write(
            "wiki/concepts/vector-indexing.md",
            "---\ntitle: \"Vector Indexing\"\ncategory: \"concept\"\n---\n\n# Vector Indexing\nUses SQLite to store embeddings.",
            None,
        )
        .unwrap();

    let lint = wiki.maintain().lint().unwrap();
    assert_eq!(lint.uningested_sources.len(), 1);
    assert_eq!(
        lint.uningested_sources[0].expected_wiki_rel_path,
        "wiki/sources/external/nested/paper.md"
    );
    assert!(lint.is_source_pending("sources/external/nested/paper.md"));
    assert!(
        lint.orphan_wiki_pages
            .contains(&"wiki/concepts/vector-indexing.md".to_string())
    );
    assert!(lint.unlinked_mentions.iter().any(|u| {
        u.page_rel_path == "wiki/concepts/vector-indexing.md"
            && u.target_entity_or_concept == "sqlite"
    }));
    assert!(!lint.is_healthy);
}

#[test]
fn lint_preserves_whole_word_mentions_for_unicode_and_punctuated_names() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    let files = wiki.files();
    for (path, title) in [
        ("ca-phe.md", "Cà Phê"),
        ("e-mail.md", "E-mail"),
        ("o'reilly.md", "O'Reilly"),
        ("data_store.md", "Data_Store"),
        ("---.md", "---"),
        ("foo_bar.md", "foo_bar"),
        ("cat.md", "cat"),
    ] {
        let path = format!("wiki/entities/{path}");
        let body = format!("---\ntitle: \"{title}\"\ncategory: entity\n---\nEntity page.");
        files.write(&path, &body, None).unwrap();
    }
    files
        .write(
            "wiki/syntheses/mentions.md",
            "---\ncategory: synthesis\n---\nCà Phê, e-mail, O'Reilly, data_store and --- are names. `foo bar` is not the underscored name. concatenate is not a whole-word mention.",
            None,
        )
        .unwrap();

    let mut found: Vec<_> = wiki
        .maintain()
        .lint()
        .unwrap()
        .unlinked_mentions
        .into_iter()
        .filter(|mention| mention.page_rel_path == "wiki/syntheses/mentions.md")
        .map(|mention| mention.target_entity_or_concept)
        .collect();
    found.sort();

    assert_eq!(found, ["---", "ca-phe", "data_store", "e-mail", "o'reilly"]);
}

#[test]
fn lint_reports_broken_links_flags_and_missing_frontmatter() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    wiki.files()
        .write(
            "wiki/concepts/a.md",
            "# A\nSee [[nowhere]].\nTODO: finish this\n",
            None,
        )
        .unwrap();
    let lint = wiki.maintain().lint().unwrap();
    assert_eq!(lint.broken_links.len(), 1);
    assert_eq!(lint.broken_links[0].target_path_spec, "nowhere");
    assert_eq!(lint.broken_links[0].line_number, 2);
    assert_eq!(lint.flagged_contradictions_or_gaps.len(), 1);
    assert_eq!(
        lint.missing_frontmatter_pages,
        ["wiki/concepts/a.md".to_string()]
    );
}

#[test]
fn a_finished_ingest_is_not_pending() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    save_video(&wiki, "one", "vid-1");
    assert!(
        wiki.maintain()
            .lint()
            .unwrap()
            .is_source_pending("sources/trading/smc/one.md")
    );
    ingest(&wiki, "one", vec![]);
    assert!(
        !wiki
            .maintain()
            .lint()
            .unwrap()
            .is_source_pending("sources/trading/smc/one.md")
    );
}
