mod controller;

use std::{sync::Arc, time::Instant};

use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
};

use crate::{Catalog, MusicCommand, MusicEvent, PlaybackClock, innertube::resolve::Resolver};

use super::{AudioState, PCM_RATE, PcmOut, output};

const RING_SAMPLES: usize = PCM_RATE as usize / 2;

pub struct MusicIo {
    pub commands: mpsc::Sender<MusicCommand>,
    pub events: mpsc::UnboundedReceiver<MusicEvent>,
    pub clock: watch::Receiver<PlaybackClock>,
    pub pcm: PcmOut,
}

pub fn spawn(rt: Handle, catalog: Arc<Catalog>) -> MusicIo {
    let (resolver, http) = catalog.player_parts();
    spawn_with_resolver(&rt, resolver, http)
}

pub(super) fn spawn_with_resolver<R: Resolver + 'static>(
    rt: &Handle,
    resolver: Arc<R>,
    http: reqwest::Client,
) -> MusicIo {
    let state = Arc::new(AudioState::new());
    let (producer, pcm) = output::ring_with_state(RING_SAMPLES, Arc::clone(&state));
    let (commands, command_rx) = mpsc::channel(32);
    let (event_tx, events) = mpsc::unbounded_channel();
    let (clock_tx, clock) = watch::channel(PlaybackClock {
        generation: 0,
        position: Default::default(),
        at: Instant::now(),
        playing: false,
    });
    rt.spawn(controller::run(
        rt.clone(),
        resolver,
        http,
        state,
        producer,
        command_rx,
        event_tx,
        clock_tx,
    ));
    MusicIo {
        commands,
        events,
        clock,
        pcm,
    }
}

pub fn disabled() -> MusicIo {
    let state = Arc::new(AudioState::new());
    let (_, pcm) = output::ring_with_state(1, state);
    let (commands, mut command_rx) = mpsc::channel(8);
    let (event_tx, events) = mpsc::unbounded_channel();
    let (clock_tx, clock) = watch::channel(PlaybackClock {
        generation: 0,
        position: Default::default(),
        at: Instant::now(),
        playing: false,
    });
    tokio::spawn(async move {
        while let Some(command) = command_rx.recv().await {
            if let MusicCommand::Play { generation, .. } = command {
                let _ = event_tx.send(MusicEvent::Failed {
                    generation,
                    reason: crate::PlayFailure::NoOutput,
                });
                clock_tx.send_replace(PlaybackClock {
                    generation,
                    position: Default::default(),
                    at: Instant::now(),
                    playing: false,
                });
            }
        }
    });
    MusicIo {
        commands,
        events,
        clock,
        pcm,
    }
}
