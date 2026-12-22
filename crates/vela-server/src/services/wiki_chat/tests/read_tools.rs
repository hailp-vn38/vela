use super::super::{read_tools::*, run::MAX_TOOL_RESULT_CHARS};
use ::wiki::ToolResult;

#[test]
fn query_tool_result_lists_every_hit_within_the_bound() {
    let results: Vec<_> = (0..10)
        .map(|index| {
            serde_json::json!({
                "rel_path": format!("wiki/page-{index}.md"),
                "title": format!("Page {index}"),
                "score": 0.5,
                "snippet": format!("\"evidence {index}\"\n{}", "x\n".repeat(3_000)),
                "outgoing_links": vec!["wiki/other.md"; 200],
            })
        })
        .collect();
    let outcome = ToolResult {
        tool: "wiki_query".into(),
        content: String::new(),
        metadata: serde_json::json!({"count": 10, "results": results}),
        truncated: false,
    };

    let bounded = tool_result_for_llm("wiki_query", outcome, MAX_TOOL_RESULT_CHARS);

    assert!(serde_json::to_string(&bounded).unwrap().len() <= MAX_TOOL_RESULT_CHARS + 32);
    assert_eq!(bounded["untrusted_data"], true);
    let content = bounded["content"].as_str().unwrap();
    for index in 0..10 {
        assert!(content.contains(&format!("wiki/page-{index}.md | Page {index}")));
        assert!(content.contains(&format!("\"evidence {index}\"")));
    }
}

#[test]
fn pinned_paths_must_be_vault_pages_within_the_limit() {
    for bad in [
        "../secret.md",
        "wiki/../../secret.md",
        "/etc/passwd",
        "logs/app.md",
        "wiki\\known.md",
    ] {
        assert!(pinned_read_calls(vec![bad.to_owned()]).is_none(), "{bad}");
    }
    let too_many = (0..=MAX_PINNED_FILES)
        .map(|index| format!("wiki/page-{index}.md"))
        .collect();
    assert!(pinned_read_calls(too_many).is_none());
    let calls = pinned_read_calls(vec![
        "wiki/a.md".to_owned(),
        "sources/b.md".to_owned(),
        "wiki/a.md".to_owned(),
    ])
    .unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].arguments["file"], "sources/b.md");
}
