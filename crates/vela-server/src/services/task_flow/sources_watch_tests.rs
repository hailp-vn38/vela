use super::*;

fn temp_root(name: &str) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("vela-sources-watch-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

#[test]
fn snapshot_tracks_nested_markdown_and_ignores_hidden_and_other_files() {
    let root = temp_root("nested");
    std::fs::create_dir_all(root.join("handbook/guide")).unwrap();
    std::fs::create_dir_all(root.join(".obsidian")).unwrap();
    std::fs::write(root.join("handbook/intro.md"), "# Intro").unwrap();
    std::fs::write(root.join("handbook/guide/setup.MD"), "# Setup").unwrap();
    std::fs::write(root.join("handbook/logo.png"), "png").unwrap();
    std::fs::write(root.join("handbook/.draft.md"), "hidden").unwrap();
    std::fs::write(root.join(".obsidian/notes.md"), "hidden").unwrap();

    let snapshot = snapshot_sources(&root);
    let paths: Vec<_> = snapshot.keys().cloned().collect();
    assert_eq!(
        paths,
        vec![
            PathBuf::from("handbook/guide/setup.MD"),
            PathBuf::from("handbook/intro.md"),
        ]
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn snapshot_changes_when_markdown_is_added_edited_or_removed() {
    let root = temp_root("changes");
    std::fs::write(root.join("a.md"), "one").unwrap();
    let base = snapshot_sources(&root);
    assert_eq!(base, snapshot_sources(&root));

    std::fs::write(root.join("logo.png"), "png").unwrap();
    assert_eq!(
        base,
        snapshot_sources(&root),
        "non-Markdown files are ignored"
    );

    std::fs::write(root.join("a.md"), "one more").unwrap();
    let edited = snapshot_sources(&root);
    assert_ne!(base, edited);

    std::fs::write(root.join("b.md"), "two").unwrap();
    let added = snapshot_sources(&root);
    assert_ne!(edited, added);

    std::fs::remove_file(root.join("b.md")).unwrap();
    assert_eq!(edited, snapshot_sources(&root));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn snapshot_diff_lists_added_changed_removed() {
    let root = temp_root("diff");
    std::fs::create_dir_all(root.join("sources")).unwrap();
    std::fs::create_dir_all(root.join("wiki/concepts")).unwrap();
    std::fs::write(root.join("sources/keep.md"), "same").unwrap();
    std::fs::write(root.join("sources/gone.md"), "bye").unwrap();
    std::fs::write(root.join("wiki/concepts/edit.md"), "one").unwrap();
    let before = snapshot_vault(&root);

    std::fs::remove_file(root.join("sources/gone.md")).unwrap();
    std::fs::write(root.join("wiki/concepts/edit.md"), "one more").unwrap();
    std::fs::write(root.join("wiki/concepts/new.md"), "fresh").unwrap();
    std::fs::write(root.join("wiki/.hidden.md"), "hidden").unwrap();
    let after = snapshot_vault(&root);

    assert_eq!(
        diff_snapshots(&before, &after),
        vec![
            "sources/gone.md".to_string(),
            "wiki/concepts/edit.md".to_string(),
            "wiki/concepts/new.md".to_string(),
        ]
    );
    let _ = std::fs::remove_dir_all(&root);
}
