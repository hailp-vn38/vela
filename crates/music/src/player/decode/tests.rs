use std::{sync::Arc, time::Duration};

use tokio::runtime::Handle;

use super::open;
use crate::innertube::resolve::Codec;
use crate::player::buffer::{Buffer, FileSource, Source};

#[allow(dead_code)]
#[path = "../buffer/tests/support.rs"]
mod support;

use support::{MockServer, Reply, Request};

#[tokio::test]
async fn webm_opus_decodes_the_trimmed_sample_count_through_buffer_reader() {
    let content = Arc::new(include_bytes!("../../../tests/data/opus.webm").to_vec());
    let server_content = Arc::clone(&content);
    let server = MockServer::start(move |request: Request| {
        let (start, end) = request.range.unwrap();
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
            url: server.url("/opus.webm"),
            size: content.len() as u64,
        }),
        "test-agent".into(),
        None,
        false,
    );
    let reader = buffer.reader().unwrap();

    let decoded = tokio::task::spawn_blocking(move || {
        let mut decoder = open(reader, Codec::Opus, &[]).unwrap();
        assert_eq!(decoder.rate(), 48_000);
        assert_eq!(decoder.channels(), 2);
        let mut samples = Vec::new();
        while let Some(chunk) = decoder.next() {
            samples.extend_from_slice(chunk);
        }
        samples
    })
    .await
    .unwrap();

    assert_eq!(decoded.len() / 2, 96_000);
}

#[tokio::test]
async fn webm_opus_seek_to_one_second_starts_within_ten_milliseconds() {
    let content = Arc::new(include_bytes!("../../../tests/data/opus.webm").to_vec());
    let server_content = Arc::clone(&content);
    let server = MockServer::start(move |request: Request| {
        let (start, end) = request.range.unwrap();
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
            url: server.url("/opus.webm"),
            size: content.len() as u64,
        }),
        "test-agent".into(),
        None,
        false,
    );
    let reader = buffer.reader().unwrap();

    let remaining_frames = tokio::task::spawn_blocking(move || {
        let mut decoder = open(reader, Codec::Opus, &[]).unwrap();
        decoder.seek(Duration::from_secs(1)).unwrap();
        let mut samples = 0;
        while let Some(chunk) = decoder.next() {
            samples += chunk.len();
        }
        samples / usize::from(decoder.channels())
    })
    .await
    .unwrap();

    assert!((47_520..=48_480).contains(&remaining_frames));
}

#[tokio::test]
async fn m4a_aac_trims_edit_list_and_seeks_to_one_second() {
    let content = Arc::new(include_bytes!("../../../tests/data/aac.m4a").to_vec());
    let server_content = Arc::clone(&content);
    let server = MockServer::start(move |request: Request| {
        let (start, end) = request.range.unwrap();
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
            url: server.url("/aac.m4a"),
            size: content.len() as u64,
        }),
        "test-agent".into(),
        None,
        false,
    );
    let reader = buffer.reader().unwrap();

    let (sample_frames, remaining_frames, repeated_remaining_frames) =
        tokio::task::spawn_blocking(move || {
            let mut decoder = open(reader, Codec::Aac, &[]).unwrap();
            assert_eq!(decoder.rate(), 48_000);
            assert_eq!(decoder.channels(), 2);
            let mut sample_count = 0;
            while let Some(chunk) = decoder.next() {
                sample_count += chunk.len();
            }
            decoder.seek(Duration::from_secs(1)).unwrap();
            let mut remaining_count = 0;
            while let Some(chunk) = decoder.next() {
                remaining_count += chunk.len();
            }
            decoder.seek(Duration::from_secs(1)).unwrap();
            let mut repeated_count = 0;
            while let Some(chunk) = decoder.next() {
                repeated_count += chunk.len();
            }
            (
                sample_count / usize::from(decoder.channels()),
                remaining_count / usize::from(decoder.channels()),
                repeated_count / usize::from(decoder.channels()),
            )
        })
        .await
        .unwrap();

    assert_eq!(sample_frames, 96_000);
    assert!((47_520..=48_480).contains(&remaining_frames));
    assert_eq!(repeated_remaining_frames, remaining_frames);
}

#[tokio::test]
async fn hls_aac_skips_id3_tags_and_seeks_with_segment_timing() {
    let first = Arc::new(include_bytes!("../../../tests/data/segment-0.aac").to_vec());
    let second = Arc::new(include_bytes!("../../../tests/data/segment-1.aac").to_vec());
    let server_first = Arc::clone(&first);
    let server_second = Arc::clone(&second);
    let server = MockServer::start(move |request: Request| {
        let body = match request.path.as_str() {
            "/segment/0" => server_first.as_ref().clone(),
            "/segment/1" => server_second.as_ref().clone(),
            _ => Vec::new(),
        };
        Reply::ok(body)
    })
    .await;
    let buffer = Buffer::new(
        &Handle::current(),
        reqwest::Client::new(),
        Source::Segments(vec![server.url("/segment/0"), server.url("/segment/1")]),
        "test-agent".into(),
        None,
        false,
    );
    let reader = buffer.reader().unwrap();
    let starts = [Duration::ZERO, Duration::from_micros(1_044_898)];

    let (sample_frames, remaining_frames, segment_seek_frames) =
        tokio::task::spawn_blocking(move || {
            let mut decoder = open(reader, Codec::Aac, &starts).unwrap();
            assert_eq!(decoder.rate(), 44_100);
            assert_eq!(decoder.channels(), 2);
            let mut sample_count = 0;
            while let Some(chunk) = decoder.next() {
                sample_count += chunk.len();
            }
            decoder.seek(Duration::from_secs(1)).unwrap();
            let mut remaining_count = 0;
            while let Some(chunk) = decoder.next() {
                remaining_count += chunk.len();
            }
            decoder.seek(Duration::from_millis(1_500)).unwrap();
            let mut segment_count = 0;
            while let Some(chunk) = decoder.next() {
                segment_count += chunk.len();
            }
            (
                sample_count / usize::from(decoder.channels()),
                remaining_count / usize::from(decoder.channels()),
                segment_count / usize::from(decoder.channels()),
            )
        })
        .await
        .unwrap();

    assert_eq!(sample_frames, 92_160);
    assert!((47_619..=48_501).contains(&remaining_frames));
    assert_eq!(segment_seek_frames, 26_010);
}
