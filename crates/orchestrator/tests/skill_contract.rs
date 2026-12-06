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
