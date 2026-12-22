use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use crate::{
    MusicCommand, MusicEvent,
    innertube::resolve::{Codec, Media, Mode, ResolveFuture, Resolved, Resolver},
    test_support::{MockServer, Reply},
};

use super::support::{FakeResolver, event_for, media_server, player, pump_until, send_play};

#[tokio::test]
async fn pause_resume_and_seek_while_paused_preserve_clock_and_seek_position() {
    let media = media_server(Duration::ZERO).await;
    let mut io = player(Arc::new(FakeResolver::one(
        "song",
        media.url,
        media.size,
        Some(0.0),
    )));

    send_play(&io, 4, "song", Duration::ZERO);
    let (_, reference) = pump_until(&mut io, |events, _| {
        event_for(events, 4, |event| matches!(event, MusicEvent::Ended { .. }))
    })
    .await;
    assert_eq!(reference.len(), 96_000);

    send_play(&io, 5, "song", Duration::ZERO);
    let (_, before_pause) = pump_until(&mut io, |events, samples| {
        event_for(events, 5, |event| {
            matches!(event, MusicEvent::Started { .. })
        }) && samples.len() >= 1024
    })
    .await;
    io.commands.send(MusicCommand::Pause).await.unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while io.clock.borrow().playing {
            io.clock.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    let paused_position = io.clock.borrow().position;
    assert_eq!(
        paused_position,
        Duration::from_secs_f64(before_pause.len() as f64 / 48_000.0)
    );

    let mut silence = [1.0; 64];
    assert_eq!(io.pcm.pull(&mut silence), 0);
    assert!(silence.iter().all(|sample| *sample == 0.0));
    assert_eq!(io.clock.borrow().position, paused_position);

    io.commands.send(MusicCommand::Resume).await.unwrap();
    let (_, resumed) = pump_until(&mut io, |_, samples| samples.len() >= 1024).await;
    io.commands.send(MusicCommand::Pause).await.unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while io.clock.borrow().playing {
            io.clock.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    let after_resume_position = io.clock.borrow().position;
    assert!(after_resume_position > paused_position);
    assert_eq!(
        after_resume_position,
        Duration::from_secs_f64((before_pause.len() + resumed.len()) as f64 / 48_000.0)
    );

    io.commands
        .send(MusicCommand::Seek(Duration::from_secs(1)))
        .await
        .unwrap();
    let mut silent_pull = [0.0; 32];
    tokio::time::timeout(Duration::from_secs(2), async {
        while io.clock.borrow().position < Duration::from_secs(1) {
            let _ = io.pcm.pull(&mut silent_pull);
            io.clock.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    assert!(!io.clock.borrow().playing);
    assert_eq!(io.clock.borrow().position, Duration::from_secs(1));

    io.commands.send(MusicCommand::Resume).await.unwrap();
    let (events, seek_samples) = pump_until(&mut io, |events, _| {
        event_for(events, 5, |event| matches!(event, MusicEvent::Ended { .. }))
    })
    .await;
    assert_eq!(seek_samples.len(), 48_000);
    assert!(
        events
            .iter()
            .all(|event| !matches!(event, MusicEvent::Started { .. }))
    );
    assert!(seek_matches_reference(&reference, &seek_samples));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn underrun_emits_buffering_transitions_and_pull_returns_immediately() {
    let first = Arc::new(include_bytes!("../../tests/data/segment-0.aac").to_vec());
    let second = Arc::new(include_bytes!("../../tests/data/segment-1.aac").to_vec());
    let first_bytes = Arc::clone(&first);
    let second_bytes = Arc::clone(&second);
    let server = MockServer::start(move |request| match request.path.as_str() {
        "/segment/0" => Reply::ok(first_bytes.as_ref().clone()),
        "/segment/1" => {
            std::thread::sleep(Duration::from_millis(300));
            Reply::ok(second_bytes.as_ref().clone())
        }
        _ => Reply::ok(Vec::new()),
    })
    .await;
    let resolver = Arc::new(DelayedHlsResolver {
        segments: [
            server.url("/segment/0").to_string(),
            server.url("/segment/1").to_string(),
        ],
    });
    let mut io = player(resolver);
    send_play(&io, 12, "slow", Duration::ZERO);
    let (events, samples) = pump_until(&mut io, |events, samples| {
        event_for(events, 12, |event| {
            matches!(event, MusicEvent::Ended { .. })
        }) && samples.len() >= 96_000
    })
    .await;

    let on = events
        .iter()
        .position(|event| {
            matches!(
                event,
                MusicEvent::Buffering {
                    generation: 12,
                    on: true
                }
            )
        })
        .unwrap_or_else(|| panic!("missing Buffering on: {events:?}"));
    let off = events
        .iter()
        .position(|event| {
            matches!(
                event,
                MusicEvent::Buffering {
                    generation: 12,
                    on: false
                }
            )
        })
        .unwrap_or_else(|| panic!("missing Buffering off: {events:?}"));
    assert!(on < off);
    assert_eq!(samples.len(), 96_000);
    let start = Instant::now();
    let mut output = [0.0; 512];
    let _ = io.pcm.pull(&mut output);
    assert!(start.elapsed() < Duration::from_millis(10));
}

fn seek_matches_reference(reference: &[f32], actual: &[f32]) -> bool {
    let count = 512.min(actual.len());
    (47_520..=48_480).step_by(16).any(|offset| {
        let expected = &reference[offset..offset + count];
        let got = &actual[..count];
        let dot = expected.iter().zip(got).map(|(a, b)| a * b).sum::<f32>();
        let left = expected
            .iter()
            .map(|sample| sample * sample)
            .sum::<f32>()
            .sqrt();
        let right = got.iter().map(|sample| sample * sample).sum::<f32>().sqrt();
        left > 0.0 && right > 0.0 && dot / (left * right) > 0.85
    })
}

struct DelayedHlsResolver {
    segments: [String; 2],
}

impl Resolver for DelayedHlsResolver {
    fn resolve(&self, _: &str, _: Mode) -> ResolveFuture<'_> {
        let segments = self.segments.clone();
        Box::pin(async move {
            Ok(Resolved {
                media: Media::Segments {
                    starts: vec![Duration::ZERO, Duration::from_millis(1044)],
                    urls: segments.to_vec(),
                },
                duration: Some(Duration::from_secs(2)),
                loudness_db: Some(0.0),
                codec: Codec::Aac,
                user_agent: "music-buffering-test".into(),
            })
        })
    }
}
