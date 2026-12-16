use super::Resolver;
use crate::corpus::Doc;

/// Documents in index order (`ORDER BY rel_path`), as `Corpus` returns them.
fn docs(specs: &[(&str, &[&str])]) -> Vec<Doc> {
    let mut docs: Vec<Doc> = specs
        .iter()
        .map(|(path, aliases)| {
            let is_wiki = path.starts_with("wiki/");
            let scoped = path
                .strip_prefix(if is_wiki { "wiki/" } else { "sources/" })
                .unwrap_or(path)
                .to_string();
            Doc {
                path: (*path).to_string(),
                scoped,
                is_wiki,
                mtime_ms: 0,
                title: String::new(),
                tags: Vec::new(),
                frontmatter_tags: Vec::new(),
                links: Vec::new(),
                json_map: None,
                raw_yaml: None,
                aliases: aliases.iter().map(|alias| (*alias).to_string()).collect(),
                category_value: None,
                source_file: None,
                body: None,
            }
        })
        .collect();
    docs.sort_by(|a, b| a.path.cmp(&b.path));
    docs
}

fn resolve<'d>(resolver: &'d Resolver<'_>, spec: &str, from: Option<&str>) -> Option<&'d str> {
    resolver.resolve(spec, from)
}

#[test]
fn a_path_matches_by_scope_and_by_suffix_and_prefers_the_shortest() {
    let docs = docs(&[("wiki/notes/a.md", &[]), ("wiki/x/notes/a.md", &[])]);
    let resolver = Resolver::new(&docs);
    assert_eq!(resolve(&resolver, "notes/a", None), Some("wiki/notes/a.md"));
    assert_eq!(
        resolve(&resolver, "x/notes/a.md", None),
        Some("wiki/x/notes/a.md")
    );
    assert_eq!(
        resolve(&resolver, "wiki/x/notes/a", None),
        Some("wiki/x/notes/a.md")
    );
}

#[test]
fn equally_long_path_matches_resolve_to_the_first_in_index_order() {
    let docs = docs(&[("wiki/bb/x/n.md", &[]), ("wiki/aa/x/n.md", &[])]);
    let resolver = Resolver::new(&docs);
    assert_eq!(resolve(&resolver, "x/n", None), Some("wiki/aa/x/n.md"));
}

#[test]
fn a_path_prefers_the_wiki_page_unless_the_raw_path_is_exact() {
    let docs = docs(&[
        ("sources/docs/lib.md", &[]),
        ("wiki/sources/docs/lib.md", &[]),
    ]);
    let resolver = Resolver::new(&docs);
    assert_eq!(
        resolve(&resolver, "docs/lib", None),
        Some("wiki/sources/docs/lib.md")
    );
    assert_eq!(
        resolve(&resolver, "sources/docs/lib.md", None),
        Some("sources/docs/lib.md")
    );
}

#[test]
fn a_category_link_finds_a_page_in_a_domain_folder_by_stem_or_alias() {
    let docs = docs(&[
        ("sources/rust.md", &[]),
        ("wiki/entities/lang/rust.md", &[]),
        ("wiki/entities/mascots/crab.md", &["Ferris"]),
    ]);
    let resolver = Resolver::new(&docs);
    assert_eq!(
        resolve(&resolver, "entities/rust", None),
        Some("wiki/entities/lang/rust.md")
    );
    assert_eq!(
        resolve(&resolver, "wiki/entities/ferris", None),
        Some("wiki/entities/mascots/crab.md")
    );
}

#[test]
fn a_name_prefers_the_linking_page_folder_then_the_shortest_path() {
    let docs = docs(&[("wiki/a/note.md", &[]), ("wiki/b/note.md", &[])]);
    let resolver = Resolver::new(&docs);
    assert_eq!(
        resolve(&resolver, "note", Some("wiki/b/other.md")),
        Some("wiki/b/note.md")
    );
    assert_eq!(resolve(&resolver, "note", None), Some("wiki/a/note.md"));
    assert_eq!(resolve(&resolver, "NOTE.md", None), Some("wiki/a/note.md"));
}

#[test]
fn a_name_prefers_a_file_stem_over_an_alias_and_wiki_over_raw() {
    let docs = docs(&[
        ("sources/raw/long-folder/foo.md", &[]),
        ("wiki/b.md", &["Foo"]),
        ("wiki/deep/folder/foo.md", &[]),
    ]);
    let resolver = Resolver::new(&docs);
    assert_eq!(
        resolve(&resolver, "foo", None),
        Some("wiki/deep/folder/foo.md")
    );
    assert_eq!(
        resolve(&resolver, "FOO", None),
        Some("wiki/deep/folder/foo.md")
    );
}

#[test]
fn an_alias_resolves_case_insensitively() {
    let docs = docs(&[("wiki/entities/rust.md", &["RustLang"])]);
    let resolver = Resolver::owned(&docs);
    assert_eq!(
        resolver.resolve("RUSTLANG", None),
        Some("wiki/entities/rust.md")
    );
}

#[test]
fn a_spec_is_normalised_before_matching() {
    let docs = docs(&[("wiki/notes/a.md", &[])]);
    let resolver = Resolver::new(&docs);
    assert_eq!(
        resolve(&resolver, "  ./notes\\a.md ", None),
        Some("wiki/notes/a.md")
    );
    assert_eq!(
        resolve(&resolver, "/notes/a", None),
        Some("wiki/notes/a.md")
    );
}

#[test]
fn unknown_and_empty_specs_resolve_to_nothing() {
    let docs = docs(&[("wiki/notes/a.md", &[]), ("wiki/entities/rust.md", &[])]);
    let resolver = Resolver::new(&docs);
    assert_eq!(resolve(&resolver, "", None), None);
    assert_eq!(resolve(&resolver, "  ", None), None);
    assert_eq!(resolve(&resolver, "missing", None), None);
    assert_eq!(resolve(&resolver, "other/a", None), None);
    assert_eq!(resolve(&resolver, "entities/missing", None), None);
}
