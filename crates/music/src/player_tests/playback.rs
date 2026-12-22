use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use crate::{
    MusicEvent, PlayFailure, TrackId,
    innertube::resolve::{Codec, Media, Mode, ResolveFuture, Resolved, Resolver},
    player::disabled,
    test_support::{MockServer, Reply},
};

use super::support::{
    FakeResolver, SourceSpec, event_for, event_generation, media_server, player, pump_until, rms,
    send_play,
};

#[tokio::test]
async fn play_drains_48khz_samples_and_ends_once() {
    let media = media_server(Duration::ZERO).await;
    let resolver = Arc::new(FakeResolver::one(
        "song",
        media.url.clone(),
        media.size,
        Some(0.0),
    ));
    let mut io = player(resolver);
    send_play(&io, 1, "song", Duration::ZERO);

    let (events, samples) = pump_until(&mut io, |events, _| {
        event_for(events, 1, |event| matches!(event, MusicEvent::Ended { .. }))
    })
    .await;

    assert!(event_for(
        &events,
        1,
        |event| matches!(event, MusicEvent::Started { duration, .. } if *duration == Duration::from_secs(2))
    ));
    assert_eq!(samples.len(), 96_000);
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, MusicEvent::Ended { generation: 1 }))
            .count(),
        1
    );
    assert!(!samples.iter().all(|sample| *sample == 0.0));
}

#[tokio::test]
async fn resolver_needs_account_failure_keeps_generation() {
    let mut io = player(Arc::new(FakeResolver::needs_account()));
    send_play(&io, 44, "private-song", Duration::ZERO);
    let (events, _) = pump_until(&mut io, |events, _| {
        events
            .iter()
            .any(|event| matches!(event, MusicEvent::Failed { generation: 44, .. }))
    })
    .await;

    assert!(events.iter().any(|event| matches!(
        event,
        MusicEvent::Failed {
            generation: 44,
            reason: PlayFailure::NeedsAccount
        }
    )));
}

#[tokio::test]
async fn replacement_flushes_old_ring_and_suppresses_old_generation_events() {
    let media = media_server(Duration::ZERO).await;
    let resolver = Arc::new(FakeResolver::new([
        (
            "quiet".into(),
            SourceSpec {
                url: media.url.clone(),
                size: media.size,
                loudness_db: Some(20.0),
            },
        ),
        (
            "normal".into(),
            SourceSpec {
                url: media.url.clone(),
                size: media.size,
                loudness_db: Some(0.0),
            },
        ),
    ]));
    let mut io = player(resolver);
    send_play(&io, 1, "quiet", Duration::ZERO);
    let (first_events, quiet_samples) = pump_until(&mut io, |events, samples| {
        event_for(events, 1, |event| {
            matches!(event, MusicEvent::Started { .. })
        }) && samples.len() >= 2048
    })
    .await;
    assert!(event_for(&first_events, 1, |event| matches!(
        event,
        MusicEvent::Started { .. }
    )));

    // Let the 0.5-second ring fill so replacement has to discard queued samples.
    tokio::time::sleep(Duration::from_millis(40)).await;
    send_play(&io, 2, "normal", Duration::ZERO);
    tokio::time::timeout(Duration::from_secs(1), async {
        while io.clock.borrow().generation != 2 {
            io.clock.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    let (events, normal_samples) = pump_until(&mut io, |events, samples| {
        event_for(events, 2, |event| matches!(event, MusicEvent::Ended { .. }))
            && samples.len() >= 48_000
    })
    .await;

    assert!(rms(&normal_samples) > rms(&quiet_samples) * 3.0);
    let started = events
        .iter()
        .position(|event| matches!(event, MusicEvent::Started { generation: 2, .. }))
        .unwrap();
    assert!(
        events[started..]
            .iter()
            .all(|event| event_generation(event) == 2)
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, MusicEvent::Ended { generation: 2 }))
            .count(),
        1
    );
}

#[tokio::test]
async fn refused_file_re_resolves_to_hls_and_keeps_hls_for_the_session() {
    let segment_zero = Arc::new(include_bytes!("../../tests/data/segment-0.aac").to_vec());
    let segment_one = Arc::new(include_bytes!("../../tests/data/segment-1.aac").to_vec());
    let first = Arc::clone(&segment_zero);
    let second = Arc::clone(&segment_one);
    let server = MockServer::start(move |request| match request.path.as_str() {
        "/refused" => Reply::forbidden(),
        "/segment/0" => Reply::ok(first.as_ref().clone()),
        "/segment/1" => Reply::ok(second.as_ref().clone()),
        _ => Reply::ok(Vec::new()),
    })
    .await;
    let resolver = Arc::new(FallbackResolver::new(
        server.url("/refused").to_string(),
        server.url("/segment/0").to_string(),
        server.url("/segment/1").to_string(),
    ));
    let mut io = player(Arc::clone(&resolver));

    send_play(&io, 30, "fallback", Duration::ZERO);
    let (events, samples) = pump_until(&mut io, |events, samples| {
        event_for(events, 30, |event| {
            matches!(event, MusicEvent::Ended { .. })
        }) && samples.len() >= 96_000
    })
    .await;
    assert_eq!(samples.len(), 96_000);
    assert!(resolver.modes().contains(&Mode::Hls));
    assert!(event_for(&events, 30, |event| matches!(
        event,
        MusicEvent::Ended { .. }
    )));

    send_play(&io, 31, "fallback", Duration::ZERO);
    let (_, next_samples) = pump_until(&mut io, |events, samples| {
        event_for(events, 31, |event| {
            matches!(event, MusicEvent::Ended { .. })
        }) && samples.len() >= 96_000
    })
    .await;
    assert_eq!(next_samples.len(), 96_000);
    assert_eq!(resolver.modes().last(), Some(&Mode::Hls));
}

#[tokio::test]
async fn disabled_player_fails_each_play_without_starting_audio() {
    let mut io = disabled();
    io.commands
        .send(crate::MusicCommand::Play {
            generation: 9,
            track: TrackId::from("no-output"),
            at: Duration::ZERO,
        })
        .await
        .unwrap();
    let event = tokio::time::timeout(Duration::from_secs(1), io.events.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        event,
        MusicEvent::Failed {
            generation: 9,
            reason: PlayFailure::NoOutput
        }
    );
    let mut silence = [1.0; 16];
    assert_eq!(io.pcm.pull(&mut silence), 0);
    assert!(silence.iter().all(|sample| *sample == 0.0));
}

struct FallbackResolver {
    file_url: String,
    segments: [String; 2],
    calls: AtomicUsize,
    modes: Mutex<Vec<Mode>>,
}

impl FallbackResolver {
    fn new(file_url: String, first: String, second: String) -> Self {
        Self {
            file_url,
            segments: [first, second],
            calls: AtomicUsize::new(0),
            modes: Mutex::new(Vec::new()),
        }
    }

    fn modes(&self) -> Vec<Mode> {
        self.modes.lock().unwrap().clone()
    }
}

impl Resolver for FallbackResolver {
    fn resolve(&self, _: &str, mode: Mode) -> ResolveFuture<'_> {
        let file_url = self.file_url.clone();
        let segments = self.segments.clone();
        let calls = &self.calls;
        let modes = &self.modes;
        Box::pin(async move {
            calls.fetch_add(1, Ordering::AcqRel);
            modes.lock().unwrap().push(mode);
            Ok(Resolved {
                media: match mode {
                    Mode::File => Media::File {
                        url: file_url,
                        size: Some(64_000),
                    },
                    Mode::Hls => Media::Segments {
                        starts: vec![Duration::ZERO, Duration::from_millis(1044)],
                        urls: segments.to_vec(),
                    },
                },
                duration: Some(Duration::from_secs(2)),
                loudness_db: Some(0.0),
                codec: if mode == Mode::File {
                    Codec::Opus
                } else {
                    Codec::Aac
                },
                user_agent: "music-fallback-test".into(),
            })
        })
    }
}
