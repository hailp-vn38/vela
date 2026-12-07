use super::open_with;
use crate::test_support::FakeEmbedder;
use crate::{SearchMode, SearchQuery};
use std::sync::Arc;
use tempfile::TempDir;

#[test]
fn refresh_embeds_missing_vectors() {
    let dir = TempDir::new().unwrap();
    let embedder = Arc::new(FakeEmbedder::new("fake"));
    let wiki = open_with(dir.path(), embedder.clone());
    wiki.files()
        .write("wiki/rust.md", "# Rust\nsystems notes", None)
        .unwrap();
    assert_eq!(embedder.calls(), 0);

    wiki.maintain().refresh().unwrap();
    assert_eq!(embedder.calls(), 1);
    wiki.maintain().refresh().unwrap();
    assert_eq!(embedder.calls(), 1, "nothing new to embed");

    let hits = wiki
        .search()
        .run(&SearchQuery::new("rust"), SearchMode::Vec)
        .unwrap();
    assert!(hits.iter().any(|hit| hit.path == "wiki/rust.md"));
}

#[test]
fn refresh_picks_up_files_changed_outside_the_api() {
    let dir = TempDir::new().unwrap();
    let embedder = Arc::new(FakeEmbedder::new("fake"));
    let wiki = open_with(dir.path(), embedder.clone());
    std::fs::write(dir.path().join("wiki/outside.md"), "# Outside\nnotes").unwrap();

    wiki.maintain().refresh().unwrap();
    let index = wiki.files().read("wiki/index.md").unwrap().content;
    assert!(index.contains("wiki/outside"), "{index}");
    assert_eq!(embedder.calls(), 1);
}
