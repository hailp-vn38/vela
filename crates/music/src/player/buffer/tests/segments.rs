use std::io::Read;

use tokio::runtime::Handle;

use super::super::{Buffer, Source};
use super::support::{MockServer, Reply, Request};

#[tokio::test]
async fn hls_segments_are_read_in_order() {
    let server = MockServer::start(|request: Request| {
        let body = match request.path.as_str() {
            "/segment/0" => b"first".to_vec(),
            "/segment/1" => b"second".to_vec(),
            _ => b"third".to_vec(),
        };
        Reply::ok(body)
    })
    .await;
    let urls = (0..3)
        .map(|index| server.url(&format!("/segment/{index}")))
        .collect();
    let buffer = Buffer::new(
        &Handle::current(),
        reqwest::Client::new(),
        Source::Segments(urls),
        "test-agent".into(),
        None,
        false,
    );
    let mut reader = buffer.reader().unwrap();
    let output = tokio::task::spawn_blocking(move || {
        let mut output = Vec::new();
        reader.read_to_end(&mut output).unwrap();
        output
    })
    .await
    .unwrap();

    assert_eq!(output, b"firstsecondthird");
}
