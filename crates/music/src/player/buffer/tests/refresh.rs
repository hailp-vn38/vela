use std::{
    io::Read,
    sync::{Arc, Mutex},
    time::Duration,
};

use tokio::runtime::Handle;

use super::super::{Buffer, FileSource, Refresh, Source};
use super::support::{MockServer, Reply, Request, client_resolving_to};

#[tokio::test(start_paused = true)]
async fn stalled_googlevideo_host_falls_back_to_second_host() {
    let served_hosts = Arc::new(Mutex::new(Vec::new()));
    let server_hosts = Arc::clone(&served_hosts);
    let server = MockServer::start(move |request: Request| {
        server_hosts.lock().unwrap().push(request.host.clone());
        if request.host.starts_with("rr1---") {
            Reply::stalled()
        } else {
            Reply::partial(vec![9; 65_536], 0, 65_535, 65_536)
        }
    })
    .await;
    let primary_host = "rr1---sn-a.googlevideo.com";
    let fallback_host = "rr3---sn-b.googlevideo.com";
    let client = client_resolving_to(&[primary_host, fallback_host], server.address());
    let url = server.url_on_host("/videoplayback?mn=sn-a%2Csn-b&fvip=3", primary_host);
    let buffer = Buffer::new(
        &Handle::current(),
        client,
        Source::File(FileSource { url, size: 65_536 }),
        "test-agent".into(),
        None,
        false,
    );
    let reader = buffer.reader().unwrap();
    let read = tokio::task::spawn_blocking(move || {
        let mut reader = reader;
        let mut bytes = vec![0; 1];
        reader.read_exact(&mut bytes).unwrap();
        bytes
    });

    while served_hosts.lock().unwrap().is_empty() {
        tokio::task::yield_now().await;
    }
    tokio::time::advance(Duration::from_secs(21)).await;
    while served_hosts.lock().unwrap().len() < 2 {
        tokio::task::yield_now().await;
    }
    assert_eq!(read.await.unwrap(), vec![9]);
    let hosts = served_hosts.lock().unwrap();
    assert!(hosts.iter().any(|host| host.starts_with("rr1---")));
    assert!(hosts.iter().any(|host| host.starts_with("rr3---")));
}

#[tokio::test]
async fn third_forbidden_response_marks_stream_refused() {
    let calls = Arc::new(Mutex::new(0usize));
    let server_calls = Arc::clone(&calls);
    let server = MockServer::start(move |_request: Request| {
        *server_calls.lock().unwrap() += 1;
        Reply::forbidden()
    })
    .await;
    let refreshes = Arc::new(Mutex::new(0usize));
    let refreshed = Arc::clone(&refreshes);
    let initial = server.url("/stream");
    let refresh: Refresh = Arc::new(move || {
        let refreshed = Arc::clone(&refreshed);
        let initial = initial.clone();
        Box::pin(async move {
            *refreshed.lock().unwrap() += 1;
            Ok(FileSource {
                url: initial,
                size: 65_536,
            })
        })
    });
    let buffer = Arc::new(Buffer::new(
        &Handle::current(),
        reqwest::Client::new(),
        Source::File(FileSource {
            url: server.url("/stream"),
            size: 65_536,
        }),
        "test-agent".into(),
        Some(refresh),
        false,
    ));
    let mut reader = buffer.reader().unwrap();
    let read = tokio::task::spawn_blocking(move || {
        let mut byte = [0; 1];
        reader.read_exact(&mut byte)
    })
    .await
    .unwrap();

    assert!(read.is_err());
    assert!(buffer.is_refused());
    assert_eq!(*refreshes.lock().unwrap(), 2);
    assert_eq!(*calls.lock().unwrap(), 3);
}

#[tokio::test]
async fn forbidden_block_refreshes_url_and_preserves_file_bytes() {
    let content = Arc::new(
        (0..90_000)
            .map(|index| (index % 239) as u8)
            .collect::<Vec<_>>(),
    );
    let server_content = Arc::clone(&content);
    let server = MockServer::start(move |request: Request| {
        if request.path == "/expired" {
            return Reply::forbidden();
        }
        let (start, end) = request.range.unwrap();
        Reply::partial(
            server_content[start as usize..=end as usize].to_vec(),
            start,
            end,
            server_content.len(),
        )
    })
    .await;
    let refresh_url = server.url("/fresh");
    let refresh: Refresh = Arc::new(move || {
        let url = refresh_url.clone();
        Box::pin(async move { Ok(FileSource { url, size: 90_000 }) })
    });
    let buffer = Buffer::new(
        &Handle::current(),
        reqwest::Client::new(),
        Source::File(FileSource {
            url: server.url("/expired"),
            size: content.len() as u64,
        }),
        "test-agent".into(),
        Some(refresh),
        false,
    );
    let mut reader = buffer.reader().unwrap();
    let actual = tokio::task::spawn_blocking(move || {
        let mut output = Vec::new();
        reader.read_to_end(&mut output).unwrap();
        output
    })
    .await
    .unwrap();

    assert_eq!(actual, *content);
}
