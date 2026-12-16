use crate::test_support::FakeEmbedder;
use crate::{EmbeddingProvider, Hit, Scope, SearchMode, SearchQuery, Wiki, WikiConfig};
use rusqlite::Connection;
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

fn index_db(root: &Path) -> Connection {
    Connection::open(root.join(".wiki/wiki.sqlite")).unwrap()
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
fn sync_removes_deleted_documents_and_preserves_remaining_documents() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "wiki/removed.md", "# Removed\nremoved marker");
    write(dir.path(), "wiki/kept.md", "# Kept\nkept marker");
    let embedder = Arc::new(FakeEmbedder::new("fake"));
    drop(open_with(dir.path(), &embedder));

    std::fs::remove_file(dir.path().join("wiki/removed.md")).unwrap();
    let wiki = open_with(dir.path(), &embedder);

    assert!(lex(&wiki, "removed marker").is_empty());
    assert_eq!(paths(&lex(&wiki, "kept marker")), ["wiki/kept.md"]);

    let conn = index_db(dir.path());
    let paths: Vec<String> = conn
        .prepare("SELECT rel_path FROM documents ORDER BY rel_path")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(paths, ["wiki/kept.md"]);
}

#[test]
fn generation_advances_with_document_upserts_and_removals() {
    let dir = TempDir::new().unwrap();
    let index = crate::index::Index::open(
        dir.path(),
        true,
        Arc::new(crate::LocalNgramEmbedder::default()),
    )
    .unwrap();
    let initial = index.generation().unwrap();

    write(dir.path(), "wiki/a.md", "# Alpha\nfirst version");
    index.reindex_paths(&["wiki/a.md".into()]).unwrap();
    let after_upsert = index.generation().unwrap();
    assert_eq!(after_upsert, initial + 1);

    std::fs::remove_file(dir.path().join("wiki/a.md")).unwrap();
    index.reindex_paths(&["wiki/a.md".into()]).unwrap();
    let after_remove = index.generation().unwrap();
    assert_eq!(after_remove, after_upsert + 1);

    index.reindex_paths(&["wiki/a.md".into()]).unwrap();
    assert_eq!(index.generation().unwrap(), after_remove);
}

#[test]
fn sync_writes_and_removes_more_files_than_one_write_batch() {
    const FILES: usize = 600;
    let dir = TempDir::new().unwrap();
    let index = crate::index::Index::open(
        dir.path(),
        true,
        Arc::new(crate::LocalNgramEmbedder::default()),
    )
    .unwrap();
    let count = |index: &crate::index::Index| -> i64 {
        index
            .conn()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM documents", [], |row| row.get(0))
            .unwrap()
    };
    let initial = index.generation().unwrap();

    for n in 0..FILES {
        write(
            dir.path(),
            &format!("wiki/p/{n:03}.md"),
            &format!("# Page {n}\n"),
        );
    }
    index.sync().unwrap();
    assert_eq!(count(&index), FILES as i64);
    assert_eq!(index.generation().unwrap(), initial + FILES as i64);

    std::fs::remove_dir_all(dir.path().join("wiki/p")).unwrap();
    index.sync().unwrap();
    assert_eq!(count(&index), 0);
    assert_eq!(index.generation().unwrap(), initial + 2 * FILES as i64);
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
    conn.execute_batch("CREATE TABLE stale_marker (x); PRAGMA user_version = 1;")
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

/// `raw_target`, `target_path_spec`, heading, alias, link type and line of a stored link.
type LinkRow = (String, String, Option<String>, Option<String>, String, i64);

#[test]
fn index_stores_frontmatter_tags_and_every_link_field() {
    let dir = TempDir::new().unwrap();
    write(
        dir.path(),
        "wiki/stored-link.md",
        "---\ntitle: Stored Link\ntags:\n  - Front\nMeta:\n  MixedCase: \"Value\"\n---\n# Stored Link\n[[target/note#Heading|Alias Text]]\n![[images/chart]]\n",
    );
    let _wiki = open_with(dir.path(), &Arc::new(FakeEmbedder::new("fake")));
    let conn = index_db(dir.path());

    let (frontmatter_json, raw_yaml, tags, frontmatter_tags): (
        Option<String>,
        Option<String>,
        String,
        String,
    ) = conn
        .query_row(
            "SELECT frontmatter_json, raw_yaml, tags, frontmatter_tags FROM documents WHERE rel_path = ?1",
            ["wiki/stored-link.md"],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    let frontmatter: serde_json::Value =
        serde_json::from_str(frontmatter_json.as_deref().unwrap()).unwrap();
    assert_eq!(frontmatter["title"], "Stored Link");
    assert_eq!(frontmatter["Meta"]["MixedCase"], "Value");
    assert_eq!(
        raw_yaml.as_deref(),
        Some("title: Stored Link\ntags:\n  - Front\nMeta:\n  MixedCase: \"Value\"")
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&tags).unwrap(),
        serde_json::json!(["Front"])
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&frontmatter_tags).unwrap(),
        serde_json::json!(["Front"])
    );

    let links: Vec<LinkRow> = conn
        .prepare(
            "SELECT raw_target, target_path_spec, target_heading, display_alias, link_type, line_number
             FROM document_links WHERE document_id = (SELECT id FROM documents WHERE rel_path = ?1)
             ORDER BY line_number",
        )
        .unwrap()
        .query_map(["wiki/stored-link.md"], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        links,
        [
            (
                "target/note#Heading|Alias Text".into(),
                "target/note".into(),
                Some("Heading".into()),
                Some("Alias Text".into()),
                "wikilink".into(),
                9,
            ),
            (
                "images/chart".into(),
                "images/chart".into(),
                None,
                None,
                "embed".into(),
                10,
            ),
        ]
    );
}

#[test]
fn index_updates_removed_links_and_deletes_document_links() {
    let dir = TempDir::new().unwrap();
    write(
        dir.path(),
        "wiki/links.md",
        "# Links\n[[keep]]\n[[remove]]\n",
    );
    let wiki = open_with(dir.path(), &Arc::new(FakeEmbedder::new("fake")));
    write(dir.path(), "wiki/links.md", "# Links\n[[keep]]\n");
    wiki.notice_external(["wiki/links.md"]).unwrap();
    let conn = index_db(dir.path());
    let document_id: i64 = conn
        .query_row(
            "SELECT id FROM documents WHERE rel_path = ?1",
            ["wiki/links.md"],
            |row| row.get(0),
        )
        .unwrap();
    let links: Vec<String> = conn
        .prepare(
            "SELECT raw_target FROM document_links
             WHERE document_id = ?1
             ORDER BY raw_target",
        )
        .unwrap()
        .query_map([document_id], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(links, ["keep"]);

    std::fs::remove_file(dir.path().join("wiki/links.md")).unwrap();
    wiki.notice_external(["wiki/links.md"]).unwrap();
    let conn = index_db(dir.path());
    let documents: i64 = conn
        .query_row(
            "SELECT count(*) FROM documents WHERE rel_path = ?1",
            ["wiki/links.md"],
            |row| row.get(0),
        )
        .unwrap();
    let links: i64 = conn
        .query_row(
            "SELECT count(*) FROM document_links WHERE document_id = ?1",
            [document_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(documents, 0);
    assert_eq!(links, 0);
}

#[test]
fn system_pages_are_stored_but_never_searched_or_embedded() {
    let dir = TempDir::new().unwrap();
    write(
        dir.path(),
        "wiki/index.md",
        "# Catalog\nsystemcatalogtoken [[wiki/target#Heading|Target]]\n",
    );
    let embedder = Arc::new(FakeEmbedder::new("fake"));
    let wiki = open_with(dir.path(), &embedder);
    {
        let conn = index_db(dir.path());
        let (id, needs_embedding): (i64, i64) = conn
            .query_row(
                "SELECT id, needs_embedding FROM documents WHERE rel_path = 'wiki/index.md'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(needs_embedding, 0);
        for table in [
            "documents_fts",
            "content_chunks",
            "chunk_vectors",
            "document_metadata",
        ] {
            let count: i64 = if table == "documents_fts" {
                conn.query_row(
                    "SELECT count(*) FROM documents_fts WHERE rowid = ?1",
                    [id],
                    |row| row.get(0),
                )
                .unwrap()
            } else {
                conn.query_row(
                    &format!("SELECT count(*) FROM {table} WHERE document_id = ?1"),
                    [id],
                    |row| row.get(0),
                )
                .unwrap()
            };
            assert_eq!(count, 0, "system page leaked into {table}");
        }
        let links: i64 = conn
            .query_row(
                "SELECT count(*) FROM document_links WHERE document_id = ?1",
                [id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(links, 1);
    }
    assert!(lex(&wiki, "systemcatalogtoken").is_empty());
    assert!(
        wiki.search()
            .run(&SearchQuery::new("systemcatalogtoken"), SearchMode::Vec)
            .unwrap()
            .is_empty()
    );
    assert_eq!(wiki.embed_pending().unwrap(), 0);
    assert_eq!(embedder.calls(), 1); // the vector search embeds its query only
    drop(wiki);

    let changed_embedder = Arc::new(FakeEmbedder::new("changed"));
    let wiki = open_with(dir.path(), &changed_embedder);
    assert_eq!(wiki.embed_pending().unwrap(), 0);
    assert_eq!(changed_embedder.calls(), 0);
    let conn = index_db(dir.path());
    let needs_embedding: i64 = conn
        .query_row(
            "SELECT needs_embedding FROM documents WHERE rel_path = 'wiki/index.md'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(needs_embedding, 0);
}

#[test]
fn list_paths_syncs_and_returns_scoped_ordered_limited_markdown_paths() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "sources/b.md", "# Source B\n");
    write(dir.path(), "sources/a.md", "# Source A\n");
    write(dir.path(), "wiki/z.md", "# Z\n");
    write(dir.path(), "wiki/a.md", "# A\n");
    write(dir.path(), "wiki/index.md", "# Catalog\n");
    write(dir.path(), "wiki/log.md", "# Log\n");
    write(dir.path(), "wiki/uppercase.MD", "# Uppercase extension\n");
    let wiki = open_with(dir.path(), &Arc::new(FakeEmbedder::new("fake")));

    write(dir.path(), "wiki/b.md", "# B\n");

    assert_eq!(
        wiki.list_paths(Scope::Wiki, 3).unwrap(),
        ["wiki/a.md", "wiki/b.md", "wiki/index.md"]
    );
    assert_eq!(
        wiki.list_paths(Scope::Wiki, 10).unwrap(),
        [
            "wiki/a.md",
            "wiki/b.md",
            "wiki/index.md",
            "wiki/log.md",
            "wiki/z.md"
        ]
    );
    assert_eq!(
        wiki.list_paths(Scope::Raw, 10).unwrap(),
        ["sources/a.md", "sources/b.md"]
    );
    assert_eq!(
        wiki.list_paths(Scope::All, 3).unwrap(),
        ["sources/a.md", "sources/b.md", "wiki/a.md"]
    );
    assert!(wiki.list_paths(Scope::All, 0).unwrap().is_empty());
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
