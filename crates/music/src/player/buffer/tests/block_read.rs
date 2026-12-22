use std::{
    io::{Read, Seek, SeekFrom},
    sync::{Arc, Mutex},
    time::Duration,
};

use reqwest::Url;
use tokio::runtime::Handle;

use super::super::{Buffer, FileSource, Source, network::googlevideo_fallback_host};
use super::support::{MockServer, Reply, Request};

#[test]
fn fallback_host_uses_query_or_segment_path_and_rejects_invalid_values() {
    for (raw, expected) in [
        (
            "https://rr1---sn-a.googlevideo.com/videoplayback?mn=sn-a%2Csn-b&fvip=3",
            Some("rr3---sn-b.googlevideo.com"),
        ),
        (
            "https://rr1---sn-a.googlevideo.com/mn/sn-a%2csn-b/segment?fvip=2",
            Some("rr2---sn-b.googlevideo.com"),
        ),
        (
            "https://media.example.com/videoplayback?mn=sn-a%2Csn-b&fvip=3",
            None,
        ),
        (
            "https://rr3---sn-b.googlevideo.com/videoplayback?mn=sn-a%2Cbad_cluster&fvip=3",
            None,
        ),
        (
            "https://rrx---sn-b.googlevideo.com/videoplayback?mn=sn-a%2Csn-b&fvip=3x",
            None,
        ),
        (
            "https://rr3---sn-b.googlevideo.com/videoplayback?mn=sn-a%2Csn-b&fvip=3",
            None,
        ),
    ] {
        let url = Url::parse(raw).unwrap();
        assert_eq!(googlevideo_fallback_host(&url).as_deref(), expected);
    }
}

#[tokio::test]
async fn reader_reconstructs_file_from_range_blocks() {
    let content = Arc::new(
        (0..170_000)
            .map(|index| (index % 251) as u8)
            .collect::<Vec<_>>(),
    );
    let ranges = Arc::new(Mutex::new(Vec::new()));
    let server_content = Arc::clone(&content);
    let server_ranges = Arc::clone(&ranges);
    let server = MockServer::start(move |request: Request| {
        let (start, end) = request.range.unwrap();
        server_ranges.lock().unwrap().push((start, end));
        Reply::partial(
            server_content[start as usize..=end as usize].to_vec(),
            start,
            end,
            server_content.len(),
        )
    })
    .await;
    let source = Source::File(FileSource {
        url: server.url("/stream"),
        size: content.len() as u64,
    });
    let buffer = Buffer::new(
        &Handle::current(),
        reqwest::Client::new(),
        source,
        "test-agent".into(),
        None,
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
    let mut ranges = ranges.lock().unwrap().clone();
    ranges.sort_unstable();
    assert_eq!(ranges, vec![(0, 65_535), (65_536, 169_999)]);
}

#[tokio::test]
async fn seek_prioritizes_the_requested_missing_block() {
    let content = Arc::new(vec![7; 900_000]);
    let requested = Arc::new(Mutex::new(Vec::new()));
    let server_content = Arc::clone(&content);
    let server_requested = Arc::clone(&requested);
    let server = MockServer::start(move |request: Request| {
        let (start, end) = request.range.unwrap();
        server_requested.lock().unwrap().push(start);
        Reply::partial(
            server_content[start as usize..=end as usize].to_vec(),
            start,
            end,
            server_content.len(),
        )
    })
    .await;
    let buffer = Buffer::new(
        &Handle::current(),
        reqwest::Client::new(),
        Source::File(FileSource {
            url: server.url("/stream"),
            size: content.len() as u64,
        }),
        "test-agent".into(),
        None,
        true,
    );

    while requested.lock().unwrap().len() < 2 {
        tokio::task::yield_now().await;
    }

    let mut reader = buffer.reader().unwrap();
    reader.seek(SeekFrom::Start(500_000)).unwrap();
    reader.seek(SeekFrom::Start(700_000)).unwrap();
    let mut byte = [0; 1];
    tokio::task::spawn_blocking(move || reader.read_exact(&mut byte).unwrap())
        .await
        .unwrap();

    let requested = requested.lock().unwrap();
    let target = requested
        .iter()
        .position(|start| *start == 589_824)
        .unwrap();
    let next = requested
        .iter()
        .position(|start| *start == 327_680)
        .unwrap();
    assert!(target < next, "requested ranges: {requested:?}");
}

#[tokio::test]
async fn large_file_reader_keeps_a_moving_window_and_reloads_evicted_blocks() {
    let file_size = 41u64 * 1024 * 1024;
    let ranges = Arc::new(Mutex::new(Vec::new()));
    let server_ranges = Arc::clone(&ranges);
    let server = MockServer::start(move |request: Request| {
        let (start, end) = request.range.unwrap();
        server_ranges.lock().unwrap().push(start);
        Reply::partial(
            vec![1; (end - start + 1) as usize],
            start,
            end,
            file_size as usize,
        )
    })
    .await;
    let buffer = Buffer::new(
        &Handle::current(),
        reqwest::Client::new(),
        Source::File(FileSource {
            url: server.url("/stream"),
            size: file_size,
        }),
        "test-agent".into(),
        None,
        false,
    );
    let reader = buffer.reader().unwrap();
    let (continue_tx, continue_rx) = std::sync::mpsc::channel();
    let (progress_tx, mut progress_rx) = tokio::sync::mpsc::unbounded_channel();
    let read = tokio::task::spawn_blocking(move || {
        let mut reader = reader;
        let mut byte = [0; 1];
        reader.seek(SeekFrom::Start(0)).unwrap();
        reader.read_exact(&mut byte).unwrap();
        progress_tx.send(0).unwrap();
        continue_rx.recv().unwrap();
        reader.seek(SeekFrom::Start(file_block_start(100))).unwrap();
        reader.read_exact(&mut byte).unwrap();
        progress_tx.send(1).unwrap();
        continue_rx.recv().unwrap();
        reader.seek(SeekFrom::Start(0)).unwrap();
        reader.read_exact(&mut byte).unwrap();
        progress_tx.send(2).unwrap();
    });

    progress_rx.recv().await.unwrap();
    while ranges.lock().unwrap().len() < 41 {
        tokio::task::yield_now().await;
    }
    continue_tx.send(()).unwrap();
    progress_rx.recv().await.unwrap();
    while ranges.lock().unwrap().len() < 90 {
        tokio::task::yield_now().await;
    }
    continue_tx.send(()).unwrap();
    progress_rx.recv().await.unwrap();
    read.await.unwrap();

    let ranges = ranges.lock().unwrap();
    let block_indices = ranges
        .iter()
        .map(|start| file_block_index(*start))
        .collect::<Vec<_>>();
    assert!(
        block_indices
            .iter()
            .all(|index| (0..=40).contains(index) || (92..=140).contains(index))
    );
    assert_eq!(ranges.iter().filter(|start| **start == 0).count(), 2);
    assert!(block_indices.contains(&100));
}

fn file_block_start(index: usize) -> u64 {
    if index == 0 {
        0
    } else {
        65_536 + (index as u64 - 1) * 262_144
    }
}

fn file_block_index(start: u64) -> usize {
    if start == 0 {
        0
    } else {
        1 + ((start - 65_536) / 262_144) as usize
    }
}

#[tokio::test]
async fn head_only_downloads_only_the_first_two_blocks() {
    let ranges = Arc::new(Mutex::new(Vec::new()));
    let server_ranges = Arc::clone(&ranges);
    let server = MockServer::start(move |request: Request| {
        let (start, end) = request.range.unwrap();
        server_ranges.lock().unwrap().push(start);
        Reply::partial(vec![1; (end - start + 1) as usize], start, end, 1_000_000)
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
    while ranges.lock().unwrap().len() < 2 {
        tokio::task::yield_now().await;
    }
    let extra_request = tokio::time::timeout(Duration::from_millis(50), async {
        loop {
            if ranges.lock().unwrap().len() > 2 {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await;

    assert!(extra_request.is_err());
    let mut requested = ranges.lock().unwrap().clone();
    requested.sort_unstable();
    assert_eq!(requested, vec![0, 65_536]);
    drop(buffer);
}
