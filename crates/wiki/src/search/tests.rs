use crate::test_support::FakeEmbedder;
use crate::{EmbeddingProvider, Scope, SearchMode, SearchQuery, Wiki, WikiConfig};
use std::sync::Arc;
use tempfile::TempDir;

fn wiki_in(dir: &TempDir, embedder: &Arc<FakeEmbedder>) -> Wiki {
    let provider: Arc<dyn EmbeddingProvider> = embedder.clone();
    Wiki::builder(WikiConfig::new(dir.path()))
        .embedder(provider)
        .open()
        .unwrap()
}

fn wiki_with_docs(embedder: &Arc<FakeEmbedder>) -> (TempDir, Wiki) {
    let dir = TempDir::new().unwrap();
    let wiki = wiki_in(&dir, embedder);
    let files = wiki.files();
    files
        .write(
            "wiki/a.md",
            "---\nkind: guide\n---\n# Alpha\nrust ownership",
            None,
        )
        .unwrap();
    files
        .write(
            "wiki/b.md",
            "---\nkind: note\n---\n# Beta\nrust async",
            None,
        )
        .unwrap();
    files
        .write("sources/s.md", "# Source\nrust raw material", None)
        .unwrap();
    (dir, wiki)
}

fn run(wiki: &Wiki, query: &SearchQuery, mode: SearchMode) -> Vec<String> {
    wiki.search()
        .run(query, mode)
        .unwrap()
        .into_iter()
        .map(|hit| hit.path)
        .collect()
}

#[test]
fn hybrid_before_embedding_returns_lex_results() {
    let embedder = Arc::new(FakeEmbedder::new("fake"));
    let (_dir, wiki) = wiki_with_docs(&embedder);
    let hits = run(&wiki, &SearchQuery::new("ownership"), SearchMode::Hybrid);
    assert_eq!(hits, ["wiki/a.md"]);
    assert!(run(&wiki, &SearchQuery::new("ownership"), SearchMode::Vec).is_empty());
}

#[test]
fn vec_and_hybrid_use_chunks_after_embed_pending() {
    let embedder = Arc::new(FakeEmbedder::new("fake"));
    let (_dir, wiki) = wiki_with_docs(&embedder);
    assert_eq!(wiki.embed_pending().unwrap(), 3);
    assert_eq!(wiki.embed_pending().unwrap(), 0);
    let mut vec_hits = run(&wiki, &SearchQuery::new("anything"), SearchMode::Vec);
    vec_hits.sort();
    assert_eq!(vec_hits, ["wiki/a.md", "wiki/b.md"]);
    let hybrid = run(&wiki, &SearchQuery::new("ownership"), SearchMode::Hybrid);
    assert_eq!(hybrid[0], "wiki/a.md");
}

#[test]
fn embedder_id_change_marks_vectors_stale() {
    let (dir, wiki) = wiki_with_docs(&Arc::new(FakeEmbedder::new("one")));
    wiki.embed_pending().unwrap();
    drop(wiki);
    let wiki = wiki_in(&dir, &Arc::new(FakeEmbedder::new("two")));
    assert_eq!(wiki.embed_pending().unwrap(), 3);
}

#[test]
fn scope_and_metadata_filter_narrow_results() {
    let (_dir, wiki) = wiki_with_docs(&Arc::new(FakeEmbedder::new("fake")));
    let mut all = SearchQuery::new("rust");
    all.scope = Scope::All;
    let mut hits = run(&wiki, &all, SearchMode::Lex);
    hits.sort();
    assert_eq!(hits, ["sources/s.md", "wiki/a.md", "wiki/b.md"]);

    let mut raw = SearchQuery::new("rust");
    raw.scope = Scope::Raw;
    assert_eq!(run(&wiki, &raw, SearchMode::Lex), ["sources/s.md"]);

    let mut guide = SearchQuery::new("rust");
    guide.metadata = vec![("kind".into(), "Guide".into())];
    assert_eq!(run(&wiki, &guide, SearchMode::Lex), ["wiki/a.md"]);
}

#[test]
fn lex_matches_vietnamese_without_diacritics() {
    let (_dir, wiki) = wiki_with_docs(&Arc::new(FakeEmbedder::new("fake")));
    wiki.files()
        .write("wiki/vi.md", "# Đồ thị\nkhí hậu nhiệt đới", None)
        .unwrap();
    assert_eq!(
        run(&wiki, &SearchQuery::new("khi hau do thi"), SearchMode::Lex),
        ["wiki/vi.md"]
    );
}

#[test]
fn lex_drops_pages_holding_too_few_query_words() {
    let (_dir, wiki) = wiki_with_docs(&Arc::new(FakeEmbedder::new("fake")));
    wiki.files()
        .write(
            "wiki/robot.md",
            "# Pollen Robotics\nmy croc robot kit",
            None,
        )
        .unwrap();
    // `rust` alone appears in a.md and b.md, but covers only a quarter of the words.
    assert_eq!(
        run(
            &wiki,
            &SearchQuery::new("pollen robotics croc rust"),
            SearchMode::Lex
        ),
        ["wiki/robot.md"]
    );
}

#[test]
fn lex_falls_back_to_any_word_when_no_page_has_them_all() {
    let (_dir, wiki) = wiki_with_docs(&Arc::new(FakeEmbedder::new("fake")));
    assert_eq!(
        run(
            &wiki,
            &SearchQuery::new("rust ownership borrow"),
            SearchMode::Lex
        ),
        ["wiki/a.md"]
    );
}

#[test]
fn hybrid_ignores_vectors_of_a_non_semantic_embedder() {
    let dir = TempDir::new().unwrap();
    let wiki = Wiki::builder(WikiConfig::new(dir.path())).open().unwrap();
    wiki.files()
        .write("wiki/a.md", "# Alpha\nrust ownership", None)
        .unwrap();
    wiki.files()
        .write("wiki/b.md", "# Beta\nrust async", None)
        .unwrap();
    wiki.embed_pending().unwrap();
    assert_eq!(
        run(&wiki, &SearchQuery::new("ownership"), SearchMode::Hybrid),
        ["wiki/a.md"]
    );
}
