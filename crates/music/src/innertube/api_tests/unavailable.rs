use super::support::{LocalServer, Response};
use crate::{CatalogError, innertube::api::Api};

#[tokio::test]
async fn short_home_page_without_region_context_is_unavailable() {
    let server = LocalServer::start(vec![Response {
        status: 200,
        body: "<html>not available</html>".into(),
        headers: vec![("Content-Type", "text/html")],
    }])
    .await;
    let cache_dir = tempfile::tempdir().unwrap();
    let api = Api::with_base_url(
        reqwest::Client::new(),
        cache_dir.path().to_path_buf(),
        server.base_url.clone(),
    );

    assert!(matches!(
        api.visitor_data(false).await,
        Err(CatalogError::Unavailable)
    ));
    assert_eq!(server.finish().await.len(), 1);
}
