use std::path::Path;
use tempfile::TempDir;
use wiki::{Origin, Scope, VaultEvent, Wiki, WikiConfig, WikiError, WriteTopicSource};

fn open(root: &Path) -> Wiki {
    Wiki::builder(WikiConfig::new(root)).open().unwrap()
}

fn vault_files(root: &Path) -> Vec<String> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            out.push(path.strip_prefix(root).unwrap().display().to_string());
            if path.is_dir() {
                walk(&path, root, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

#[test]
fn nested_write_creates_folders_and_round_trips() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    let applied = wiki
        .files()
        .write("sources/docs/flow/lib.md", "# Flow Library\n", None)
        .unwrap();
    assert!(dir.path().join("sources/docs/flow/lib.md").is_file());
    let page = wiki.files().read("sources/docs/flow/lib.md").unwrap();
    assert_eq!(page.content, "# Flow Library\n");
    assert_eq!(Some(page.revision), applied.revision);
    assert!(wiki.files().exists("sources/docs/flow/lib.md").unwrap());
    assert!(!wiki.files().exists("wiki/none.md").unwrap());
    assert!(matches!(
        wiki.files().read("wiki/none.md"),
        Err(WikiError::NotFound(_))
    ));
}

#[test]
fn second_wiki_on_same_root_is_a_read_only_reader() {
    let dir = TempDir::new().unwrap();
    let writer = open(dir.path());
    writer.files().write("wiki/a.md", "one", None).unwrap();
    let reader = open(dir.path());
    assert!(writer.is_writable());
    assert!(!reader.is_writable());
    assert_eq!(reader.files().read("wiki/a.md").unwrap().content, "one");

    let before = vault_files(dir.path());
    assert!(matches!(
        reader.files().write("wiki/b.md", "two", None),
        Err(WikiError::ReadOnly)
    ));
    assert!(matches!(
        reader.files().delete("wiki/a.md"),
        Err(WikiError::ReadOnly)
    ));
    assert!(matches!(
        reader.files().move_file("wiki/a.md", "wiki/c.md"),
        Err(WikiError::ReadOnly)
    ));
    assert_eq!(before, vault_files(dir.path()));
    assert!(!reader.try_acquire_write().unwrap());
}

#[test]
fn reader_becomes_writer_after_the_writer_closes() {
    let dir = TempDir::new().unwrap();
    let writer = open(dir.path());
    let reader = open(dir.path());
    drop(writer);
    let mut events = reader.subscribe();
    assert!(reader.try_acquire_write().unwrap());
    assert!(reader.is_writable());
    assert!(matches!(
        events.try_recv().unwrap(),
        VaultEvent::Lock { writable: true }
    ));
    reader
        .files()
        .write("wiki/a.md", "now writable", None)
        .unwrap();
}

#[test]
fn unsafe_paths_are_rejected_without_writing() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    let before = vault_files(dir.path());
    for bad in ["wiki/../x.md", "/etc/passwd", "../outside.md", "x.md"] {
        assert!(
            matches!(
                wiki.files().write(bad, "evil", None),
                Err(WikiError::InvalidPath(_))
            ),
            "{bad}"
        );
    }
    assert_eq!(before, vault_files(dir.path()));
    assert!(!dir.path().join("x.md").exists());
}

#[cfg(unix)]
#[test]
fn symlinks_leading_outside_the_scope_are_rejected() {
    let dir = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    std::fs::write(outside.path().join("secret.md"), "secret").unwrap();
    let wiki = open(dir.path());
    std::os::unix::fs::symlink(outside.path(), dir.path().join("wiki/escape")).unwrap();
    std::os::unix::fs::symlink(
        outside.path().join("secret.md"),
        dir.path().join("wiki/leak.md"),
    )
    .unwrap();

    assert!(matches!(
        wiki.files().write("wiki/escape/new.md", "evil", None),
        Err(WikiError::InvalidPath(_))
    ));
    assert!(matches!(
        wiki.files().write("wiki/leak.md", "evil", None),
        Err(WikiError::InvalidPath(_))
    ));
    assert!(matches!(
        wiki.files().read("wiki/leak.md"),
        Err(WikiError::InvalidPath(_))
    ));
    assert!(!outside.path().join("new.md").exists());
    assert_eq!(
        std::fs::read_to_string(outside.path().join("secret.md")).unwrap(),
        "secret"
    );
}

#[cfg(unix)]
#[test]
fn writes_reject_a_scope_directory_replaced_by_a_dangling_symlink() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    std::fs::remove_dir_all(dir.path().join("wiki")).unwrap();
    std::os::unix::fs::symlink(dir.path().join("missing"), dir.path().join("wiki")).unwrap();
    assert!(matches!(
        wiki.files().write("wiki/a.md", "evil", None),
        Err(WikiError::InvalidPath(_))
    ));
}

#[cfg(unix)]
#[test]
fn opening_rejects_a_scope_directory_symlinked_outside_the_root() {
    let dir = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("wiki")).unwrap();
    assert!(matches!(
        Wiki::builder(WikiConfig::new(dir.path())).open(),
        Err(WikiError::InvalidPath(_))
    ));
}

#[test]
fn stale_revision_conflicts_and_leaves_the_file_unchanged() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    let first = wiki.files().write("wiki/a.md", "v1", None).unwrap();
    let r1 = first.revision.unwrap();
    let second = wiki.files().write("wiki/a.md", "v2", Some(&r1)).unwrap();

    let err = wiki
        .files()
        .write("wiki/a.md", "v3", Some(&r1))
        .unwrap_err();
    match err {
        WikiError::Conflict { current } => assert_eq!(Some(current), second.revision),
        other => panic!("expected conflict, got {other:?}"),
    }
    assert_eq!(wiki.files().read("wiki/a.md").unwrap().content, "v2");
    assert!(matches!(
        wiki.files().write("wiki/missing.md", "x", Some(&r1)),
        Err(WikiError::NotFound(_))
    ));
}

#[test]
fn creating_never_replaces_an_existing_document() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    wiki.files().create("wiki/a.md", "v1").unwrap();
    assert!(matches!(
        wiki.files().create("wiki/a.md", "v2"),
        Err(WikiError::AlreadyExists(_))
    ));
    assert_eq!(wiki.files().read("wiki/a.md").unwrap().content, "v1");

    let source = |body: &str| WriteTopicSource {
        topic_folder: "ai/notes".into(),
        file_stem: Some("daily".into()),
        title: "Daily".into(),
        raw_body: body.into(),
        body_heading: None,
        tags: vec![],
        extra_frontmatter: vec![],
        header_bullets: vec![],
        preview_chars: None,
    };
    let save = |body: &str| {
        wiki.files()
            .write_new_topic_source(source(body))
            .unwrap()
            .path
    };
    assert_eq!(save("one"), "sources/ai/notes/daily.md");
    assert_eq!(save("two"), "sources/ai/notes/daily-2.md");
    assert_eq!(save("two"), "sources/ai/notes/daily-2.md");
    let first = wiki.files().read("sources/ai/notes/daily.md").unwrap();
    assert!(first.content.contains("one"));
}

#[test]
fn every_write_move_and_delete_emits_one_event() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    let mut events = wiki.subscribe();

    wiki.files().write("wiki/a.md", "x", None).unwrap();
    wiki.files()
        .origin(Origin::Mcp)
        .move_file("wiki/a.md", "wiki/deep/b.md")
        .unwrap();
    wiki.files().delete("wiki/deep/b.md").unwrap();

    let mut seen = Vec::new();
    while let Ok(event) = events.try_recv() {
        seen.push(event);
    }
    assert_eq!(seen.len(), 3);
    assert!(
        matches!(&seen[0], VaultEvent::Changed { paths, origin: Origin::Server }
        if paths == &["wiki/a.md"])
    );
    assert!(
        matches!(&seen[1], VaultEvent::Changed { paths, origin: Origin::Mcp }
        if paths == &["wiki/a.md", "wiki/deep/b.md"])
    );
    assert!(matches!(&seen[2], VaultEvent::Changed { paths, .. } if paths == &["wiki/deep/b.md"]));
    assert!(
        !dir.path().join("wiki/deep").exists(),
        "empty folder pruned"
    );
}

#[test]
fn watcher_reports_of_own_writes_are_not_re_emitted() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    wiki.files().write("wiki/a.md", "x", None).unwrap();
    let mut events = wiki.subscribe();
    assert!(!wiki.notice_external(["wiki/a.md"]).unwrap());
    assert!(events.try_recv().is_err());

    std::fs::write(dir.path().join("wiki/a.md"), "edited elsewhere").unwrap();
    assert!(wiki.notice_external(["wiki/a.md"]).unwrap());
    assert!(matches!(
        events.try_recv().unwrap(),
        VaultEvent::External { .. }
    ));
}

#[test]
fn move_refuses_overwrite_and_cross_scope() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    wiki.files().write("wiki/a.md", "a", None).unwrap();
    wiki.files().write("wiki/b.md", "b", None).unwrap();
    assert!(wiki.files().move_file("wiki/a.md", "wiki/b.md").is_err());
    assert!(wiki.files().move_file("wiki/a.md", "sources/a.md").is_err());
    assert!(matches!(
        wiki.files().move_file("wiki/none.md", "wiki/c.md"),
        Err(WikiError::NotFound(_))
    ));
    assert_eq!(wiki.files().read("wiki/b.md").unwrap().content, "b");
}

#[test]
fn tree_shows_both_scopes() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    wiki.files()
        .write("sources/docs/flow/lib.md", "x", None)
        .unwrap();
    wiki.files()
        .write("wiki/entities/rust.md", "x", None)
        .unwrap();
    let sources = wiki.files().tree(Scope::Raw).unwrap();
    assert_eq!(sources.name, "sources");
    assert_eq!(sources.children[0].children[0].children[0].name, "lib.md");
    let all = wiki.files().tree(Scope::All).unwrap();
    assert_eq!(all.children.len(), 2);
}

#[test]
fn topic_source_is_saved_under_a_sanitised_folder_with_frontmatter() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    let written = wiki
        .files()
        .write_topic_source(WriteTopicSource {
            topic_folder: "Algo Trading/MQL5 DCA".into(),
            file_stem: None,
            title: "Giới thiệu PD Arrays".into(),
            raw_body: "line one\nline two".into(),
            body_heading: None,
            tags: vec!["#mql5".into()],
            extra_frontmatter: vec![("video_id".into(), serde_json::json!("abc"))],
            header_bullets: vec![],
            preview_chars: None,
        })
        .unwrap();
    assert_eq!(
        written.path,
        "sources/algo-trading/mql5-dca/gioi-thieu-pd-arrays.md"
    );
    assert_eq!(
        written.expected_wiki_path,
        "wiki/sources/algo-trading/mql5-dca/gioi-thieu-pd-arrays.md"
    );
    assert_eq!(
        (written.domain.as_str(), written.topic.as_str()),
        ("algo-trading", "mql5-dca")
    );
    assert_eq!(written.body_line_count, 2);
    assert!(
        written
            .agent_output
            .starts_with("RAW_SOURCE_SAVED: sources/algo-trading")
    );

    let page = wiki.files().read(&written.path).unwrap();
    let parsed = wiki::parse_frontmatter(&page.content);
    assert_eq!(parsed.title.as_deref(), Some("Giới thiệu PD Arrays"));
    assert!(parsed.tags.contains(&"mql5".to_string()));
    assert!(parsed.tags.contains(&"wiki/source".to_string()));
    assert!(page.content.contains("video_id: \"abc\""));
}
