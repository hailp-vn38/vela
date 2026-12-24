use super::*;

#[tokio::test]
async fn private_addresses_are_refused() {
    let workspace = HtmlWorkspace::default();
    for url in [
        "http://127.0.0.1:8000/api/admin/system",
        "http://169.254.169.254/latest/meta-data/",
        "http://localhost:1/",
        "file:///etc/passwd",
    ] {
        let error = workspace.fetch(url).await.unwrap_err();
        assert_eq!(error.code, "URL_BLOCKED", "{url}");
    }
}

#[test]
fn the_cache_expires_and_drops_fetched_pages_before_rendered_ones() {
    let workspace = HtmlWorkspace::default();
    let page = "x".repeat(MAX_PAGE_BYTES);
    workspace.insert_cached_html("https://a.test/rendered", page.clone());
    for index in 0..5 {
        workspace.insert(format!("https://a.test/{index}"), page.clone(), CACHE_TTL);
    }
    assert!(workspace.cached("https://a.test/rendered").is_some());
    assert!(workspace.cached("https://a.test/0").is_none());
    assert!(workspace.cached("https://a.test/4").is_some());

    workspace.insert("https://a.test/old".into(), "x".into(), Duration::ZERO);
    assert!(workspace.cached("https://a.test/old").is_none());
}
