use super::{call, fixture};
use crate::tools::{Access, CallCtx, Policy, ReadBudget};
use serde_json::json;

#[test]
fn budget_follows_the_context_limit() {
    assert_eq!(ReadBudget::for_context_limit(8_000).default_lines, 110);
    assert_eq!(
        ReadBudget::for_context_limit(32_000).max_window_chars,
        16_000
    );
    let large = ReadBudget::for_context_limit(200_000);
    assert_eq!((large.default_lines, large.max_window_chars), (400, 36_000));
    assert_eq!(ReadBudget::default(), large);
}

#[tokio::test]
async fn long_result_is_truncated_by_budget() {
    let (_dir, wiki) = fixture();
    let body: String = (1..=600)
        .map(|n| format!("line {n} of the long page\n"))
        .collect();
    wiki.files().write("wiki/long.md", &body, None).unwrap();
    let ctx = CallCtx {
        budget: ReadBudget::for_context_limit(8_000),
        ..CallCtx::new(Access::ReadOnly)
    };
    let args = json!({"file": "wiki/long.md", "max_lines": 600});
    let result = wiki.tools().call(&ctx, "wiki_get", args).await.unwrap();
    assert!(result.truncated);
    assert!(result.content.contains("[truncated"));
    assert!(result.content.len() <= 5_200 + 256);
}

#[tokio::test]
async fn policy_cap_applies_when_smaller_than_the_budget() {
    let (_dir, wiki) = fixture();
    let body: String = (1..=300).map(|n| format!("row {n}\n")).collect();
    wiki.files().write("wiki/rows.md", &body, None).unwrap();
    let tools = wiki.tools().with_policy(Policy {
        max_result_chars: 1_000,
        ..Policy::mcp_default()
    });
    let args = json!({"file": "wiki/rows.md"});
    let result = call(&tools, Access::ReadOnly, "wiki_get", args)
        .await
        .unwrap();
    assert!(result.truncated);
    assert!(serde_json::to_string(&result.to_value()).unwrap().len() <= 1_000);
}

#[tokio::test]
async fn short_result_is_not_truncated() {
    let (_dir, wiki) = fixture();
    wiki.files()
        .write("wiki/short.md", "# Short\n", None)
        .unwrap();
    let args = json!({"file": "wiki/short.md"});
    let result = call(&wiki.tools(), Access::ReadOnly, "wiki_get", args)
        .await
        .unwrap();
    assert!(!result.truncated);
    assert!(result.content.contains("# Short"));
}
