use std::sync::Arc;

use super::super::{Media, Mode, Resolver, YouTube};
use crate::innertube::api::Api;

#[tokio::test]
#[ignore = "requires YouTube Music credentials and a current anonymous player API"]
async fn live_resolution_returns_a_googlevideo_url() {
    let cache_dir = tempfile::tempdir().unwrap();
    let api = Arc::new(Api::new(
        reqwest::Client::new(),
        cache_dir.path().to_path_buf(),
    ));
    let resolver = YouTube::new(api);
    let resolved = resolver.resolve("dQw4w9WgXcQ", Mode::File).await.unwrap();
    assert!(match resolved.media {
        Media::File { url, .. } => url.contains("googlevideo.com"),
        Media::Segments { .. } => false,
    });
}
