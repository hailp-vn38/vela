use super::*;
fn temp_engine() -> (Wiki, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("crawl-publish-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let engine = Wiki::builder(wiki::WikiConfig::new(&root)).open().unwrap();
    (engine, root)
}

#[test]
fn url_path_is_stable_and_scoped() {
    let first = Url::parse("https://example.test/news/hello-world?source=x").unwrap();
    let second = Url::parse("https://example.test/news/hello-world?source=y").unwrap();
    let path = wiki_path("example-flow", &first);
    assert_eq!(path, wiki_path("example-flow", &first));
    assert!(path.starts_with("crawl/example-flow/hello-world-"));
    assert_ne!(path, wiki_path("example-flow", &second));
}

#[tokio::test]
async fn publish_converts_selected_content_and_atomically_writes_frontmatter() {
    let (engine, temp) = temp_engine();
    let url = Url::parse("https://example.test/news/hello").unwrap();
    let hash = [0xab; 32];
    let published = write_page(
            &engine,
            "example-flow",
            "Asia/Ho_Chi_Minh",
            &url,
            "<body><main><h1>Title</h1><p>Hello <strong>world</strong>.</p><script>secret()</script></main><aside>outside</aside></body>",
            None,
            &hash,
            false,
        )
        .await
        .unwrap();
    let body = engine
        .files()
        .read(&format!("sources/{}", published.wiki_path))
        .unwrap()
        .content;
    assert!(body.contains("source_url: \"https://example.test/news/hello\""));
    assert!(body.contains("crawl_flow: \"example-flow\""));
    assert!(body.contains("authenticated: false"));
    assert!(body.contains("+07:00"));
    assert!(body.contains("# Title"));
    assert!(body.contains("Hello **world**."));
    assert!(!body.contains("secret()"));
    assert!(!body.contains("outside"));
    let entries = std::fs::read_dir(temp.join("sources/crawl/example-flow"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name())
        .collect::<Vec<_>>();
    assert_eq!(entries.len(), 1);
    assert!(!entries[0].to_string_lossy().starts_with('.'));
    drop(engine);
    let _ = std::fs::remove_dir_all(temp);
}

#[tokio::test]
async fn deeply_nested_markup_is_published_without_exhausting_the_stack() {
    let (engine, temp) = temp_engine();
    let url = Url::parse("https://example.test/deep").unwrap();
    let html = format!(
        "<body><main>{}deep text{}</main></body>",
        "<div>".repeat(10_000),
        "</div>".repeat(10_000)
    );
    let published = write_page(
        &engine,
        "example-flow",
        "UTC",
        &url,
        &html,
        None,
        &[0; 32],
        false,
    )
    .await
    .unwrap();
    let body = engine
        .files()
        .read(&format!("sources/{}", published.wiki_path))
        .unwrap()
        .content;
    assert!(body.contains("deep text"));
    let _ = std::fs::remove_dir_all(temp);
}
