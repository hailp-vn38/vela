use std::{
    io::{Seek, SeekFrom},
    sync::{Arc, Mutex},
    time::Duration,
};

use tokio::runtime::Handle;

use super::super::{Buffer, FileSource, Source};
use super::support::{MockServer, Reply, Request};

#[tokio::test]
async fn dropping_last_reader_cancels_an_active_request() {
    let (closed_tx, mut closed_rx) = tokio::sync::mpsc::unbounded_channel();
    let requests = Arc::new(Mutex::new(0));
    let server_requests = Arc::clone(&requests);
    let server = MockServer::start(move |_request: Request| {
        *server_requests.lock().unwrap() += 1;
        Reply::stalled_with_close(closed_tx.clone())
    })
    .await;
    let buffer = Buffer::new(
        &Handle::current(),
        reqwest::Client::new(),
        Source::File(FileSource {
            url: server.url("/stream"),
            size: 65_536,
        }),
        "test-agent".into(),
        None,
        false,
    );
    let mut reader = buffer.reader().unwrap();
    reader.seek(SeekFrom::Start(0)).unwrap();
    while *requests.lock().unwrap() == 0 {
        tokio::task::yield_now().await;
    }
    drop(reader);

    tokio::time::timeout(Duration::from_secs(1), closed_rx.recv())
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn dropping_preload_cancels_a_request_without_waiting_for_timeout() {
    let (closed_tx, mut closed_rx) = tokio::sync::mpsc::unbounded_channel();
    let requests = Arc::new(Mutex::new(0));
    let server_requests = Arc::clone(&requests);
    let server = MockServer::start(move |_request: Request| {
        *server_requests.lock().unwrap() += 1;
        Reply::stalled_with_close(closed_tx.clone())
    })
    .await;
    let buffer = Buffer::new(
        &Handle::current(),
        reqwest::Client::new(),
        Source::File(FileSource {
            url: server.url("/stream"),
            size: 1_000_000,
        }),
        "test-agent".into(),
        None,
        true,
    );
    while *requests.lock().unwrap() == 0 {
        tokio::task::yield_now().await;
    }
    drop(buffer);

    tokio::time::timeout(Duration::from_secs(1), closed_rx.recv())
        .await
        .unwrap()
        .unwrap();
}
