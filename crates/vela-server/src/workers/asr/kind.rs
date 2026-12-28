use std::sync::{Arc, mpsc};

use crate::{
    audio::PcmF32Mono,
    providers::{AsrError, AsrEvent, AsrProvider, AsrResult, AsrSession},
    workers::{
        WorkerIdentity,
        retained::{ResettableSession, Retained, RetainedPool},
        slot::{DeadlinePurpose, Observation, SlotPhase, Termination, Transition, WorkerKind},
    },
};

use super::{AsrCommand, AsrWorkerEvent};

pub(super) struct AsrKind;

impl WorkerKind for AsrKind {
    type Provider = dyn AsrProvider;
    type Session = dyn AsrSession;
    type Error = AsrError;
    type Command = AsrCommand;
    type Event = AsrWorkerEvent;

    const THREAD_NAME: &'static str = "asr-native";
    const SUBSYSTEM: &'static str = "voice.asr";
    const POOL_DEGRADED_EVENT: &'static str = "asr_session_pool_degraded";

    fn open(provider: &Self::Provider) -> Result<Box<Self::Session>, Self::Error> {
        provider.open()
    }

    fn warmup(session: &mut Self::Session) -> Result<(), Self::Error> {
        if !session.needs_warmup() {
            return Ok(());
        }
        session.push_pcm(&PcmF32Mono::new(vec![0.0; 16_000], 16_000))?;
        if session.finish()?.text().len() > 32_768 {
            return Err(AsrError::Failed("invalid ASR readiness response".into()));
        }
        Ok(())
    }

    fn retained_session(session: Retained<Self::Session>) -> Box<Self::Session> {
        Box::new(session)
    }

    fn transition(command: &Self::Command, phase: SlotPhase) -> Transition {
        match command {
            AsrCommand::Push(_) if phase == SlotPhase::Active => Transition::Keep,
            AsrCommand::Push(_) => Transition::Reject,
            AsrCommand::Finish => Transition::Arm(DeadlinePurpose::Settle),
            AsrCommand::Cancel => Transition::Arm(DeadlinePurpose::Cleanup),
        }
    }

    fn observe(event: &Self::Event) -> Observation {
        match event {
            AsrWorkerEvent::Final { .. }
            | AsrWorkerEvent::Failed { .. }
            | AsrWorkerEvent::Cancelled { .. } => Observation::Released,
            _ => Observation::None,
        }
    }

    fn identity(event: &Self::Event) -> &WorkerIdentity {
        match event {
            AsrWorkerEvent::Opened { identity }
            | AsrWorkerEvent::Final { identity, .. }
            | AsrWorkerEvent::Failed { identity }
            | AsrWorkerEvent::Cancelled { identity }
            | AsrWorkerEvent::FinalTimedOut { identity }
            | AsrWorkerEvent::CleanupTimedOut { identity } => identity,
        }
    }

    fn opened(identity: WorkerIdentity) -> Self::Event {
        AsrWorkerEvent::Opened { identity }
    }

    fn failed(identity: WorkerIdentity) -> Self::Event {
        AsrWorkerEvent::Failed { identity }
    }

    fn timed_out(purpose: DeadlinePurpose, identity: WorkerIdentity) -> Self::Event {
        match purpose {
            DeadlinePurpose::Settle => AsrWorkerEvent::FinalTimedOut { identity },
            DeadlinePurpose::Cleanup => AsrWorkerEvent::CleanupTimedOut { identity },
        }
    }

    fn run(
        session: &mut Self::Session,
        identity: &WorkerIdentity,
        commands: &mpsc::Receiver<Self::Command>,
        _emit: &mut dyn FnMut(Self::Event) -> bool,
    ) -> Termination<Self::Event> {
        while let Ok(command) = commands.recv() {
            match command {
                AsrCommand::Push(pcm) => {
                    if session.push_pcm(&pcm).is_err() {
                        return Termination::Immediate(AsrWorkerEvent::Failed {
                            identity: identity.clone(),
                        });
                    }
                }
                AsrCommand::Finish => {
                    return match session.finish() {
                        Ok(result) => {
                            let (text, segments) = result.into_parts();
                            Termination::Immediate(AsrWorkerEvent::Final {
                                identity: identity.clone(),
                                text,
                                segments,
                            })
                        }
                        Err(_) => Termination::Immediate(AsrWorkerEvent::Failed {
                            identity: identity.clone(),
                        }),
                    };
                }
                AsrCommand::Cancel => {
                    session.cancel();
                    // Preserve ASR's cleanup acknowledgement ordering in both sourcing modes.
                    return Termination::Deferred(AsrWorkerEvent::Cancelled {
                        identity: identity.clone(),
                    });
                }
            }
        }
        Termination::Silent
    }
}

impl ResettableSession for dyn AsrSession {
    type Error = AsrError;

    fn reset_retained(&mut self) -> Result<(), Self::Error> {
        self.reset()
    }
}

impl Retained<dyn AsrSession> {
    /// An utterance that failed on its own leaves the pool healthy; the drop resets the session.
    fn track_asr<T>(&mut self, result: Result<T, AsrError>) -> Result<T, AsrError> {
        match result {
            Err(error @ AsrError::Utterance(_)) => Err(error),
            result => self.track(result),
        }
    }
}

impl AsrSession for Retained<dyn AsrSession> {
    fn push_pcm(&mut self, pcm: &PcmF32Mono) -> Result<Vec<AsrEvent>, AsrError> {
        self.mark_in_use();
        let result = self.session_mut().push_pcm(pcm);
        self.track_asr(result)
    }

    fn finish(&mut self) -> Result<AsrResult, AsrError> {
        self.mark_in_use();
        let result = self.session_mut().finish();
        let result = self.track_asr(result)?;
        self.reset_session()?;
        Ok(result)
    }

    fn cancel(&mut self) {
        self.mark_in_use();
        self.session_mut().cancel();
    }

    fn reset(&mut self) -> Result<(), AsrError> {
        self.reset_session()
    }
}

/// Where a standalone ASR diagnostic gets its session: the provider directly, or the runtime's
/// Retained Session Pool so diagnostics never open a second native model.
#[derive(Clone)]
pub(super) enum AsrSessionSource {
    Provider(Arc<dyn AsrProvider>),
    Retained(Arc<RetainedPool<dyn AsrSession>>),
}

impl AsrSessionSource {
    pub(super) fn open(&self) -> Result<Box<dyn AsrSession>, AsrError> {
        match self {
            Self::Provider(provider) => provider.open(),
            Self::Retained(pool) => pool
                .take()
                .map(|session| Box::new(session) as Box<dyn AsrSession>)
                .ok_or_else(|| AsrError::Failed("retained ASR capacity unavailable".into())),
        }
    }
}
