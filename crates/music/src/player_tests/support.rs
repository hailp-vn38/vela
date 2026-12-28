use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use tokio::time::sleep;

use crate::{
    MusicEvent, TrackId,
    innertube::resolve::{Codec, Media, Mode, ResolveError, ResolveFuture, Resolved, Resolver},
    player::MusicIo,
    test_support::{MockServer, Reply},
};

pub fn player<R: Resolver + 'static>(resolver: Arc<R>) -> MusicIo {
    super::super::runtime::spawn_with_resolver(
        &tokio::runtime::Handle::current(),
        resolver,
        reqwest::Client::new(),
    )
}

#[derive(Clone)]
pub struct SourceSpec {
    pub url: String,
    pub size: usize,
    pub loudness_db: Option<f32>,
}

pub struct FakeResolver {
    sources: HashMap<String, SourceSpec>,
    needs_account: bool,
    calls: Arc<AtomicUsize>,
}

impl FakeResolver {
    pub fn one(id: &str, url: String, size: usize, loudness_db: Option<f32>) -> Self {
        Self::new([(
            id.to_owned(),
            SourceSpec {
                url,
                size,
                loudness_db,
            },
        )])
    }

    pub fn new(sources: impl IntoIterator<Item = (String, SourceSpec)>) -> Self {
        Self {
            sources: sources.into_iter().collect(),
            needs_account: false,
            calls: Arc::new(AtomicUsize::new(0)),
        }
    }

    pub fn needs_account() -> Self {
        Self {
            sources: HashMap::new(),
            needs_account: true,
            calls: Arc::new(AtomicUsize::new(0)),
        }
    }

    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::Acquire)
    }
}

impl Resolver for FakeResolver {
    fn resolve(&self, id: &str, _mode: Mode) -> ResolveFuture<'_> {
        let id = id.to_owned();
        let source = self.sources.get(&id).cloned();
        let needs_account = self.needs_account;
        let calls = Arc::clone(&self.calls);
        Box::pin(async move {
            calls.fetch_add(1, Ordering::AcqRel);
            if needs_account {
                return Err(ResolveError::NeedsAccount);
            }
            let source = source.ok_or(ResolveError::NotPlayable)?;
            Ok(Resolved {
                media: Media::File {
                    url: source.url,
                    size: Some(source.size as u64),
                },
                duration: Some(Duration::from_secs(2)),
                loudness_db: source.loudness_db,
                codec: Codec::Opus,
                user_agent: "music-test".into(),
            })
        })
    }
}

pub struct MediaServer {
    _server: MockServer,
    pub url: String,
    pub size: usize,
    pub requests: Arc<AtomicUsize>,
}

pub async fn media_server(delay: Duration) -> MediaServer {
    let media = Arc::new(include_bytes!("../../tests/data/opus.webm").to_vec());
    let bytes = Arc::clone(&media);
    let requests = Arc::new(AtomicUsize::new(0));
    let request_count = Arc::clone(&requests);
    let server = MockServer::start(move |request| {
        request_count.fetch_add(1, Ordering::AcqRel);
        if !delay.is_zero() {
            std::thread::sleep(delay);
        }
        let Some((start, end)) = request.range else {
            return Reply::ok(bytes.as_ref().clone());
        };
        let end = end.min(bytes.len() as u64 - 1);
        Reply::partial(
            bytes[start as usize..=end as usize].to_vec(),
            start,
            end,
            bytes.len(),
        )
    })
    .await;
    let url = server.url("/fixture.webm").to_string();
    MediaServer {
        _server: server,
        url,
        size: media.len(),
        requests,
    }
}

pub fn send_play(io: &MusicIo, generation: u64, id: &str, at: Duration) {
    io.commands
        .try_send(crate::MusicCommand::Play {
            generation,
            track: TrackId::from(id),
            at,
        })
        .unwrap();
}

pub async fn pump_until(
    io: &mut MusicIo,
    done: impl Fn(&[MusicEvent], &[f32]) -> bool,
) -> (Vec<MusicEvent>, Vec<f32>) {
    let mut events = Vec::new();
    let mut samples = Vec::new();
    let completed = tokio::time::timeout(Duration::from_secs(8), async {
        let mut buffer = [0.0; 4096];
        loop {
            let count = io.pcm.pull(&mut buffer);
            samples.extend_from_slice(&buffer[..count]);
            while let Ok(event) = io.events.try_recv() {
                events.push(event);
            }
            if done(&events, &samples) {
                return true;
            }
            sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .is_ok();
    assert!(
        completed,
        "player did not reach requested state; events={events:?}, samples={}",
        samples.len()
    );
    (events, samples)
}

pub fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32).sqrt()
}

pub fn event_for(
    events: &[MusicEvent],
    generation: u64,
    test: impl Fn(&MusicEvent) -> bool,
) -> bool {
    events
        .iter()
        .any(|event| event_generation(event) == generation && test(event))
}

pub fn event_generation(event: &MusicEvent) -> u64 {
    match event {
        MusicEvent::Started { generation, .. }
        | MusicEvent::Buffering { generation, .. }
        | MusicEvent::Ended { generation }
        | MusicEvent::Failed { generation, .. } => *generation,
    }
}
