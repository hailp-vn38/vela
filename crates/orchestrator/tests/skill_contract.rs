use orchestrator::{scan_skill_catalog, valid_skill_id};

#[tokio::test]
async fn scan_skips_invalid_and_oversized_skills() {
    let root = tempfile::tempdir().unwrap();
    for id in ["good", "Bad", "oversized"] {
        std::fs::create_dir(root.path().join(id)).unwrap();
    }
    std::fs::write(
        root.path().join("good/SKILL.md"),
        "---\nname: Good\ndescription: Useful\n---\nInstructions\n",
    )
    .unwrap();
    std::fs::write(
        root.path().join("Bad/SKILL.md"),
        "---\nname: Bad\ndescription: Bad\n---\nBody\n",
    )
    .unwrap();
    std::fs::write(root.path().join("oversized/SKILL.md"), "x".repeat(200)).unwrap();
    let scan = scan_skill_catalog(root.path(), 100).await.unwrap();
    assert_eq!(
        scan.skills
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["good"]
    );
    assert_eq!(scan.skipped.len(), 2);
    assert!(!valid_skill_id("Bad"));
}

#[test]
fn skill_document_round_trip_and_validation() {
    use orchestrator::{SkillDocument, SkillDocumentError, valid_skill_id};

    assert!(valid_skill_id("wiki-ingest"));
    assert!(!valid_skill_id("Bad_ID"));

    let raw = "---\nname: \"wiki-ingest\"\ndescription: \"Compile sources: entities & concepts\"\n---\n\n# Wiki Ingest\n\nStep 1: Read source.\n";
    let doc = SkillDocument::parse("wiki-ingest", raw, 64 * 1024).unwrap();
    assert_eq!(doc.id, "wiki-ingest");
    assert_eq!(doc.name, "wiki-ingest");
    assert_eq!(doc.description, "Compile sources: entities & concepts");
    assert_eq!(doc.body, "# Wiki Ingest\n\nStep 1: Read source.");

    let rendered = doc.render().unwrap();
    assert_eq!(
        rendered,
        "---\nname: \"wiki-ingest\"\ndescription: \"Compile sources: entities & concepts\"\n---\n\n# Wiki Ingest\n\nStep 1: Read source.\n",
        "documents without requires_tools retain the existing render bytes"
    );
    let reparsed = SkillDocument::parse("wiki-ingest", &rendered, 64 * 1024).unwrap();
    assert_eq!(reparsed, doc);

    let with_requirements = "---\nname: alpha\ndescription: desc\nrequires_tools: fetch_html, wiki_page_write, markdown_create, fetch_html\n---\n\nbody\n";
    let parsed_requirements = SkillDocument::parse("alpha", with_requirements, 64 * 1024).unwrap();
    assert_eq!(
        parsed_requirements.requires_tools,
        vec!["fetch_html", "wiki_page_write", "markdown_create"],
        "duplicate tool names are removed without changing declaration order"
    );
    let requirements_rendered = parsed_requirements.render().unwrap();
    assert!(
        requirements_rendered
            .contains("requires_tools: fetch_html, wiki_page_write, markdown_create\n")
    );
    assert_eq!(
        SkillDocument::parse("alpha", &requirements_rendered, 64 * 1024).unwrap(),
        parsed_requirements
    );
    assert_eq!(
        SkillDocument::parse(
            "alpha",
            "---\nname: alpha\ndescription: desc\nrequires_tools: Bad-Tool\n---\nbody\n",
            64 * 1024
        ),
        Err(SkillDocumentError::InvalidField("requires_tools"))
    );

    // Rejects quotes or newlines in frontmatter fields so round-trip never corrupts
    let bad_quote = SkillDocument {
        id: "wiki-ingest".into(),
        name: "bad \"quote\"".into(),
        description: "ok".into(),
        body: "body".into(),
        requires_tools: Vec::new(),
    };
    assert_eq!(
        bad_quote.render(),
        Err(SkillDocumentError::InvalidField("name"))
    );

    let bad_newline = SkillDocument {
        id: "wiki-ingest".into(),
        name: "ok".into(),
        description: "line1\nline2".into(),
        body: "body".into(),
        requires_tools: Vec::new(),
    };
    assert_eq!(
        bad_newline.render(),
        Err(SkillDocumentError::InvalidField("description"))
    );

    // Rejects empty body
    assert_eq!(
        SkillDocument::parse(
            "wiki-ingest",
            "---\nname: a\ndescription: b\n---\n   \n",
            1024
        ),
        Err(SkillDocumentError::EmptyBody)
    );

    // Rejects oversized document
    assert_eq!(
        SkillDocument::parse("wiki-ingest", raw, 10),
        Err(SkillDocumentError::TooLarge {
            size: raw.len(),
            max_bytes: 10
        })
    );
}

#[test]
fn skill_id_rules() {
    for id in ["rust-review", "a", "plan_2", "0day"] {
        assert!(valid_skill_id(id));
    }
    for id in [
        "",
        "../x",
        "a/b",
        "A",
        "-a",
        "a b",
        ".hidden",
        &"a".repeat(65),
    ] {
        assert!(!valid_skill_id(id));
    }
}

#[cfg(unix)]
#[tokio::test]
async fn at15_symlink_and_traversal_are_denied() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(
        outside.path().join("SKILL.md"),
        "---\nname: secret\ndescription: secret\n---\nsecret",
    )
    .unwrap();
    std::fs::create_dir(root.path().join("evil")).unwrap();
    symlink(
        outside.path().join("SKILL.md"),
        root.path().join("evil/SKILL.md"),
    )
    .unwrap();
    symlink(outside.path(), root.path().join("linked")).unwrap();
    let scan = scan_skill_catalog(root.path(), 16 * 1024).await.unwrap();
    assert!(scan.skills.is_empty());
    assert!(scan.skipped.iter().any(|(id, _)| id == "evil"));
    assert!(scan.skipped.iter().any(|(id, _)| id == "linked"));
    assert!(!valid_skill_id("../outside"));
}
