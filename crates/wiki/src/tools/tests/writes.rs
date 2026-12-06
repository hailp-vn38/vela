use super::{call, fixture, mcp};
use crate::tools::Access::ReadWrite;
use serde_json::json;

#[tokio::test]
async fn write_tools_preserve_patch_ingest_and_delete_compatibility() {
    let (dir, wiki) = fixture();
    let tools = mcp(&wiki);
    call(&tools, ReadWrite, "wiki_write_file",
        json!({"scope":"wiki","rel_path":"concepts/patch.md","content":"# Patch\n\nSee [[Old Page]].\n"}))
        .await.unwrap();
    let patched = call(&tools, ReadWrite, "wiki_patch_file",
        json!({"rel_path":"concepts/patch.md","target_text":"Old Page","replacement_text":"New Page"}))
        .await.unwrap();
    assert!(patched.content.contains("concepts/patch.md"));
    let text = std::fs::read_to_string(dir.path().join("wiki/concepts/patch.md")).unwrap();
    assert!(text.contains("[[New Page]]"));

    let ingested = call(
        &tools,
        ReadWrite,
        "wiki_ingest_source",
        json!({
            "source_rel_path":"notes/provided.md",
            "raw_source_content":"# Source\n\nSupplied source content.",
            "title":"Provided source",
            "one_line_summary":"Supplied summary.",
            "wiki_markdown_body":"# Provided source\n\nSupplied wiki content.",
            "tags":["provided"],"related_entities":[],"related_concepts":[]
        }),
    )
    .await
    .unwrap();
    assert_eq!(
        ingested.metadata["source_rel_path"],
        "sources/notes/provided.md"
    );
    assert!(dir.path().join("sources/notes/provided.md").exists());
    let wiki_path = ingested.metadata["wiki_rel_path"].as_str().unwrap();
    assert!(dir.path().join(wiki_path).exists());

    let synthesis = call(
        &tools,
        ReadWrite,
        "wiki_file_synthesis",
        json!({
            "rel_path":"answer-without-extension",
            "query":"Which approach should we use?",
            "title":"Approach comparison",
            "one_line_summary":"A focused comparison summary.",
            "markdown_body":"## Recommendation\n\nUse the simpler approach.",
            "tags":["architecture"]
        }),
    )
    .await
    .unwrap();
    assert_eq!(
        synthesis.metadata["rel_path"],
        "wiki/syntheses/answer-without-extension.md"
    );
    assert!(dir.path().join("wiki/log.md").exists());

    let deleted = call(
        &tools,
        ReadWrite,
        "wiki_delete_file",
        json!({"scope":"wiki","rel_path":"concepts/patch.md"}),
    )
    .await
    .unwrap();
    assert_eq!(deleted.metadata["rel_path"], "concepts/patch.md");
    assert_eq!(deleted.metadata["deleted"], true);
    assert!(!dir.path().join("wiki/concepts/patch.md").exists());
}

#[tokio::test]
async fn patch_appends_and_rejects_missing_targets() {
    let (_dir, wiki) = fixture();
    let tools = wiki.tools();
    call(
        &tools,
        ReadWrite,
        "wiki_write_file",
        json!({"rel_path":"a.md","content":"# A\n"}),
    )
    .await
    .unwrap();
    call(
        &tools,
        ReadWrite,
        "wiki_patch_file",
        json!({"rel_path":"a.md","append_text":"tail"}),
    )
    .await
    .unwrap();
    let page = wiki.files().read("wiki/a.md").unwrap();
    assert!(page.content.ends_with("tail\n"));
    let missing = call(
        &tools,
        ReadWrite,
        "wiki_patch_file",
        json!({"rel_path":"a.md","target_text":"zzz","replacement_text":"y"}),
    )
    .await;
    assert!(matches!(
        missing,
        Err(crate::tools::ToolError::InvalidArguments(_))
    ));
}

#[tokio::test]
async fn deleting_a_missing_file_reports_not_deleted() {
    let (_dir, wiki) = fixture();
    let result = call(
        &wiki.tools(),
        ReadWrite,
        "wiki_delete_file",
        json!({"rel_path":"gone.md"}),
    )
    .await
    .unwrap();
    assert_eq!(result.metadata["deleted"], false);
}

#[tokio::test]
async fn ingest_requires_its_fields() {
    let (_dir, wiki) = fixture();
    let result = call(
        &wiki.tools(),
        ReadWrite,
        "wiki_ingest_source",
        json!({"source_rel_path":"a.md"}),
    )
    .await;
    assert!(matches!(
        result,
        Err(crate::tools::ToolError::InvalidArguments(_))
    ));
}
