mod commands;
mod messages;
mod output;
mod state;

use std::{sync::Arc, time::Duration};

use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
    task::AbortHandle,
    time::{MissedTickBehavior, interval},
};

use crate::{
    MusicCommand, MusicEvent, PlaybackClock, TrackId,
    innertube::resolve::{Mode, Resolver},
};

use super::super::{AudioState, PcmIn, playback::Prepared};
use state::{Active, Message, Pending};

#[allow(clippy::too_many_arguments)]
pub(super) async fn run<R: Resolver + 'static>(
    rt: Handle,
    resolver: Arc<R>,
    http: reqwest::Client,
    audio: Arc<AudioState>,
    producer: PcmIn,
    commands: mpsc::Receiver<MusicCommand>,
    events: mpsc::UnboundedSender<MusicEvent>,
    clock: watch::Sender<PlaybackClock>,
) {
    let (tx, rx) = mpsc::unbounded_channel();
    Controller {
        rt,
        resolver,
        http,
        audio,
        producer: Some(producer),
        commands,
        events,
        clock,
        tx,
        rx,
        active: None,
        pending: None,
        preloading: None,
        preloaded: None,
        latest: None,
        force_hls: false,
        resolving: None,
        stop_epoch_pending: false,
    }
    .run_loop()
    .await;
}

struct Controller<R> {
    rt: Handle,
    resolver: Arc<R>,
    http: reqwest::Client,
    audio: Arc<AudioState>,
    producer: Option<PcmIn>,
    commands: mpsc::Receiver<MusicCommand>,
    events: mpsc::UnboundedSender<MusicEvent>,
    clock: watch::Sender<PlaybackClock>,
    tx: mpsc::UnboundedSender<Message>,
    rx: mpsc::UnboundedReceiver<Message>,
    active: Option<Active>,
    pending: Option<Pending>,
    /// The one track being preloaded; results for any other track are dropped.
    preloading: Option<TrackId>,
    preloaded: Option<(TrackId, Mode, Prepared)>,
    latest: Option<u64>,
    force_hls: bool,
    resolving: Option<AbortHandle>,
    stop_epoch_pending: bool,
}

impl<R: Resolver + 'static> Controller<R> {
    async fn run_loop(mut self) {
        let mut timer = interval(Duration::from_millis(100));
        timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                command = self.commands.recv() => match command {
                    Some(command) => self.command(command),
                    None => break,
                },
                message = self.rx.recv() => if let Some(message) = message { self.message(message); },
                _ = timer.tick() => self.tick(),
            }
        }
        self.stop_active();
    }
}
