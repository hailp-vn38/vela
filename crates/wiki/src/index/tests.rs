use crate::test_support::FakeEmbedder;
use crate::{EmbeddingProvider, Hit, SearchMode, SearchQuery, Wiki, WikiConfig};
use std::path::Path;
use std::sync::Arc;
use tempfile::TempDir;

fn open_with(root: &Path, embedder: &Arc<FakeEmbedder>) -> Wiki {
    let provider: Arc<dyn EmbeddingProvider> = embedder.clone();
    Wiki::builder(WikiConfig::new(root))
        .embedder(provider)
        .open()
        .unwrap()
}

fn lex(wiki: &Wiki, text: &str) -> Vec<Hit> {
    wiki.search()
        .run(&SearchQuery::new(text), SearchMode::Lex)
        .unwrap()
}

fn paths(hits: &[Hit]) -> Vec<&str> {
    hits.iter().map(|hit| hit.path.as_str()).collect()
}

fn write(root: &Path, relative: &str, content: &str) {
    let target = root.join(relative);
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(target, content).unwrap();
}

fn listing(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn open_does_not_call_embedder() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "wiki/a.md", "# Alpha\nrust notes");
    let embedder = Arc::new(FakeEmbedder::new("fake"));
    drop(open_with(dir.path(), &embedder));
    assert_eq!(embedder.calls(), 0);

    embedder.set_failing(true);
    let wiki = open_with(dir.path(), &embedder);
    assert_eq!(embedder.calls(), 0);
    assert_eq!(paths(&lex(&wiki, "rust")), ["wiki/a.md"]);
}

#[test]
fn open_syncs_only_changed_files() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "wiki/a.md", "# Alpha\nrust notes");
    write(dir.path(), "wiki/b.md", "# Beta\nother notes");
    let embedder = Arc::new(FakeEmbedder::new("fake"));
    let first = open_with(dir.path(), &embedder);
    assert!(first.index_total_changes() > 0);
    drop(first);

    let second = open_with(dir.path(), &embedder);
    assert_eq!(second.index_total_changes(), 0);
    drop(second);

    write(dir.path(), "wiki/b.md", "# Beta\nchanged text zebra");
    let third = open_with(dir.path(), &embedder);
    assert!(third.index_total_changes() > 0);
    assert_eq!(paths(&lex(&third, "zebra")), ["wiki/b.md"]);
    assert_eq!(paths(&lex(&third, "rust")), ["wiki/a.md"]);
}

#[test]
fn write_updates_index_of_that_file() {
    let dir = TempDir::new().unwrap();
    let wiki = open_with(dir.path(), &Arc::new(FakeEmbedder::new("fake")));
    assert!(lex(&wiki, "quokka").is_empty());
    wiki.files()
        .write("wiki/new.md", "# New\nquokka facts", None)
        .unwrap();
    assert_eq!(paths(&lex(&wiki, "quokka")), ["wiki/new.md"]);
    wiki.files()
        .move_file("wiki/new.md", "wiki/moved.md")
        .unwrap();
    assert_eq!(paths(&lex(&wiki, "quokka")), ["wiki/moved.md"]);
    wiki.files().delete("wiki/moved.md").unwrap();
    assert!(lex(&wiki, "quokka").is_empty());
}

#[test]
fn schema_version_mismatch_rebuilds() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "wiki/a.md", "# Alpha\nrust notes");
    let embedder = Arc::new(FakeEmbedder::new("fake"));
    drop(open_with(dir.path(), &embedder));

    let db = dir.path().join(".wiki/wiki.sqlite");
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute_batch("CREATE TABLE stale_marker (x); PRAGMA user_version = 999;")
        .unwrap();
    drop(conn);

    let wiki = open_with(dir.path(), &embedder);
    assert_eq!(paths(&lex(&wiki, "rust")), ["wiki/a.md"]);
    drop(wiki);
    let conn = rusqlite::Connection::open(&db).unwrap();
    let stale: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'stale_marker'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(stale, 0);
}

#[test]
fn reader_never_writes_vault() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "wiki/a.md", "# Alpha\nrust notes");
    let embedder = Arc::new(FakeEmbedder::new("fake"));
    let writer = open_with(dir.path(), &embedder);
    let before = listing(&dir.path().join(".wiki"));

    let reader = open_with(dir.path(), &embedder);
    assert!(!reader.is_writable());
    assert_eq!(paths(&lex(&reader, "rust")), ["wiki/a.md"]);
    assert_eq!(listing(&dir.path().join(".wiki")), before);
    drop(writer);
}

#[test]
fn notice_external_reindexes_changed_paths() {
    let dir = TempDir::new().unwrap();
    let wiki = open_with(dir.path(), &Arc::new(FakeEmbedder::new("fake")));
    write(dir.path(), "wiki/ext.md", "# Ext\nplatypus habitat");
    assert!(lex(&wiki, "platypus").is_empty());
    wiki.notice_external(["wiki/ext.md"]).unwrap();
    assert_eq!(paths(&lex(&wiki, "platypus")), ["wiki/ext.md"]);

    std::fs::remove_file(dir.path().join("wiki/ext.md")).unwrap();
    wiki.notice_external(["wiki/ext.md"]).unwrap();
    assert!(lex(&wiki, "platypus").is_empty());
}
