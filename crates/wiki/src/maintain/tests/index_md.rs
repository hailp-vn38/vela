use super::open;
use tempfile::TempDir;

#[test]
fn write_wiki_page_updates_index_md() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    wiki.files()
        .write(
            "wiki/rust.md",
            "---\ntitle: \"Rust\"\nsummary: \"Systems language\"\n---\n\n# Rust\n",
            None,
        )
        .unwrap();
    let index = wiki.files().read("wiki/index.md").unwrap().content;
    assert!(index.contains("[[wiki/rust|Rust]]"), "{index}");
    assert!(index.contains("Systems language"), "{index}");
}

#[test]
fn index_md_groups_pages_by_category_and_skips_system_pages() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    let files = wiki.files();
    files
        .write("wiki/entities/rust.md", "# Rust\nA language.", None)
        .unwrap();
    files
        .write("wiki/concepts/bm25.md", "# BM25\nRanking.", None)
        .unwrap();
    let index = files.read("wiki/index.md").unwrap().content;
    let entities = index.find("## Entities").unwrap();
    let concepts = index.find("## Concepts").unwrap();
    let rust = index.find("wiki/entities/rust").unwrap();
    let bm25 = index.find("wiki/concepts/bm25").unwrap();
    assert!(entities < rust && rust < concepts && concepts < bm25);
    assert!(!index.contains("[[wiki/index"));
    assert!(!index.contains("[[wiki/log"));
}

#[test]
fn index_md_uses_the_first_prose_snippet_when_summary_is_missing() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    wiki.files()
        .write(
            "wiki/concepts/search.md",
            "---\ntitle: Search\ncategory: concept\n---\n\n# Search\n\n> Not the summary.\n\nThe first prose line points to [[wiki/target|Target]].\nA later line must not replace it.\n",
            None,
        )
        .unwrap();

    let index = wiki.files().read("wiki/index.md").unwrap().content;
    assert!(
        index.contains("— The first prose line points to Target."),
        "{index}"
    );
    assert!(
        !index.contains("A later line must not replace it."),
        "{index}"
    );
}

#[test]
fn deleting_a_page_removes_its_index_entry() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    wiki.files().write("wiki/a.md", "# A\n", None).unwrap();
    wiki.files().delete("wiki/a.md").unwrap();
    let index = wiki.files().read("wiki/index.md").unwrap().content;
    assert!(!index.contains("wiki/a"), "{index}");
}

#[test]
fn writing_a_raw_source_does_not_create_index_md() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    wiki.files().write("sources/x.md", "# X\n", None).unwrap();
    assert!(!wiki.files().exists("wiki/index.md").unwrap());
}
