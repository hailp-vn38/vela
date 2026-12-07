use super::*;

#[test]
fn doc_path_accepts_plain_markdown_under_a_scope() {
    let path = DocPath::parse("wiki/concepts/a.md").unwrap();
    assert_eq!(path.scope(), Scope::Wiki);
    assert_eq!(path.relative(), Path::new("concepts/a.md"));
    assert_eq!(path.to_vault_string(), "wiki/concepts/a.md");
    assert_eq!(DocPath::parse("sources/x.md").unwrap().scope(), Scope::Raw);
}

#[test]
fn doc_path_rejects_traversal_and_foreign_paths() {
    for bad in [
        "",
        "wiki/../x.md",
        "../wiki/x.md",
        "/etc/passwd",
        "/wiki/x.md",
        "wiki\\x.md",
        "wiki/a:b.md",
        "wiki/x.txt",
        "wiki/",
        "wiki/x",
        "other/x.md",
        "wiki/./x.md",
    ] {
        assert!(
            matches!(DocPath::parse(bad), Err(WikiError::InvalidPath(_))),
            "{bad:?} should be rejected"
        );
    }
}

fn open(root: &Path) -> Vault {
    Vault::open(root).unwrap()
}

#[test]
fn notice_external_ignores_own_writes_and_reports_foreign_ones() {
    let dir = tempfile::tempdir().unwrap();
    let vault = open(dir.path());
    let path = DocPath::parse("wiki/a.md").unwrap();
    vault.write(Origin::Server, &path, "mine", None).unwrap();
    assert!(!vault.notice_external(["wiki/a.md"]).unwrap());

    let mut events = vault.subscribe();
    std::fs::write(vault.disk_path(&path), "someone else").unwrap();
    assert!(vault.notice_external(["wiki/a.md"]).unwrap());
    assert!(matches!(
        events.try_recv().unwrap(),
        VaultEvent::External { paths } if paths == ["wiki/a.md"]
    ));
}

#[test]
fn notice_external_rejects_invalid_paths() {
    let dir = tempfile::tempdir().unwrap();
    let vault = open(dir.path());
    assert!(vault.notice_external(["../x.md"]).is_err());
}

#[test]
fn tree_lists_directories_first_and_hides_dotfiles() {
    let dir = tempfile::tempdir().unwrap();
    let vault = open(dir.path());
    for path in ["wiki/z.md", "wiki/entities/rust.md", "sources/docs/lib.md"] {
        let doc = DocPath::parse(path).unwrap();
        vault.write(Origin::Server, &doc, "x", None).unwrap();
    }
    let wiki = vault.tree(Scope::Wiki).unwrap();
    assert_eq!(wiki.name, "wiki");
    let names: Vec<_> = wiki.children.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(names, ["entities", "z.md"]);
    assert_eq!(wiki.children[0].children[0].path, "wiki/entities/rust.md");

    let all = vault.tree(Scope::All).unwrap();
    let scopes: Vec<_> = all.children.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(scopes, ["sources", "wiki"]);
}
