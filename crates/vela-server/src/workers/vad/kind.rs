use std::sync::mpsc;

use crate::{
    audio::PcmF32Mono,
    providers::{VadError, VadInput, VadProvider, VadSession},
    workers::{
        WorkerIdentity,
        retained::{ResettableSession, Retained},
    },
};

use super::{VadCommand, VadWorkerEvent};
use crate::workers::slot::{
    DeadlinePurpose, Observation, SlotPhase, Termination, Transition, WorkerKind,
};

pub(super) struct VadKind;

impl WorkerKind for VadKind {
    type Provider = dyn VadProvider;
    type Session = dyn VadSession;
    type Error = VadError;
    type Command = VadCommand;
    type Event = VadWorkerEvent;

    const THREAD_NAME: &'static str = "vad-native";
    const SUBSYSTEM: &'static str = "voice.vad";
    const POOL_DEGRADED_EVENT: &'static str = "vad_session_pool_degraded";

    fn open(provider: &Self::Provider) -> Result<Box<Self::Session>, Self::Error> {
        provider.open()
    }

    fn warmup(session: &mut Self::Session) -> Result<(), Self::Error> {
        let probability = session.push(VadInput {
            pcm: vec![0.0; 512],
            start_sample: 0,
        })?;
        if probability.start_sample != 0
            || probability.end_sample != 512
            || !probability.probability.is_finite()
            || !(0.0..=1.0).contains(&probability.probability)
        {
            return Err(VadError::Failed("invalid VAD readiness response".into()));
        }
        Ok(())
    }

    fn retained_session(session: Retained<Self::Session>) -> Box<Self::Session> {
        Box::new(session)
    }

    fn transition(command: &Self::Command, phase: SlotPhase) -> Transition {
        match command {
            VadCommand::Push { .. } if phase == SlotPhase::Active => Transition::Keep,
            VadCommand::Push { .. } => Transition::Reject,
            VadCommand::Reset { .. } if phase == SlotPhase::Active => {
                Transition::Arm(DeadlinePurpose::Settle)
            }
            VadCommand::Reset { .. } => Transition::Reject,
            VadCommand::Close => Transition::Arm(DeadlinePurpose::Cleanup),
        }
    }

    fn observe(event: &Self::Event) -> Observation {
        match event {
            VadWorkerEvent::ResetDone { .. } => Observation::Settled,
            VadWorkerEvent::Closed { .. } | VadWorkerEvent::Failed { .. } => Observation::Released,
            _ => Observation::None,
        }
    }

    fn identity(event: &Self::Event) -> &WorkerIdentity {
        match event {
            VadWorkerEvent::Opened { identity }
            | VadWorkerEvent::Probability { identity, .. }
            | VadWorkerEvent::SpeechStart { identity, .. }
            | VadWorkerEvent::SpeechEnd { identity, .. }
            | VadWorkerEvent::ResetDone { identity, .. }
            | VadWorkerEvent::Closed { identity }
            | VadWorkerEvent::Failed { identity }
            | VadWorkerEvent::ResetTimedOut { identity }
            | VadWorkerEvent::CleanupTimedOut { identity } => identity,
        }
    }

    fn opened(identity: WorkerIdentity) -> Self::Event {
        VadWorkerEvent::Opened { identity }
    }

    fn failed(identity: WorkerIdentity) -> Self::Event {
        VadWorkerEvent::Failed { identity }
    }

    fn timed_out(purpose: DeadlinePurpose, identity: WorkerIdentity) -> Self::Event {
        match purpose {
            DeadlinePurpose::Settle => VadWorkerEvent::ResetTimedOut { identity },
            DeadlinePurpose::Cleanup => VadWorkerEvent::CleanupTimedOut { identity },
        }
    }

    fn run(
        session: &mut Self::Session,
        identity: &WorkerIdentity,
        commands: &mpsc::Receiver<Self::Command>,
        emit: &mut dyn FnMut(Self::Event) -> bool,
    ) -> Termination<Self::Event> {
        let mut rechunker = VadRechunker::default();
        while let Ok(command) = commands.recv() {
            match command {
                VadCommand::Push { cycle, pcm } => {
                    let inputs = match rechunker.push(pcm) {
                        Ok(inputs) => inputs,
                        Err(()) => {
                            return Termination::Immediate(VadWorkerEvent::Failed {
                                identity: identity.clone(),
                            });
                        }
                    };
                    for input in inputs {
                        let start_sample = input.start_sample;
                        let probability = match session.push(input) {
                            Ok(probability) => probability,
                            Err(_) => {
                                return Termination::Immediate(VadWorkerEvent::Failed {
                                    identity: identity.clone(),
                                });
                            }
                        };
                        if probability.start_sample != start_sample
                            || probability.end_sample != start_sample + 512
                        {
                            return Termination::Immediate(VadWorkerEvent::Failed {
                                identity: identity.clone(),
                            });
                        }
                        if !emit(VadWorkerEvent::Probability {
                            identity: identity.clone(),
                            cycle,
                            probability,
                        }) {
                            return Termination::Silent;
                        }
                    }
                }
                VadCommand::Reset { cycle } => match session.reset() {
                    Ok(()) => {
                        rechunker.reset();
                        let _ = emit(VadWorkerEvent::ResetDone {
                            identity: identity.clone(),
                            cycle,
                        });
                    }
                    Err(_) => {
                        return Termination::Immediate(VadWorkerEvent::Failed {
                            identity: identity.clone(),
                        });
                    }
                },
                VadCommand::Close => match session.close() {
                    Ok(()) => {
                        return Termination::Immediate(VadWorkerEvent::Closed {
                            identity: identity.clone(),
                        });
                    }
                    Err(_) => {
                        return Termination::Immediate(VadWorkerEvent::Failed {
                            identity: identity.clone(),
                        });
                    }
                },
            }
        }
        Termination::Silent
    }
}

impl ResettableSession for dyn VadSession {
    type Error = VadError;

    fn reset_retained(&mut self) -> Result<(), Self::Error> {
        self.reset()
    }
}

impl VadSession for Retained<dyn VadSession> {
    fn push(&mut self, input: VadInput) -> Result<crate::providers::VadProbability, VadError> {
        self.mark_in_use();
        let result = self.session_mut().push(input);
        self.track(result)
    }

    fn reset(&mut self) -> Result<(), VadError> {
        self.reset_session()
    }

    fn close(&mut self) -> Result<(), VadError> {
        let result = self.session_mut().close();
        self.track(result)?;
        self.reset_session()
    }
}

/// Keeps the 960-sample transport timeline separate from Silero's 512-sample contract.
#[derive(Default)]
pub(in crate::workers) struct VadRechunker {
    pending: Vec<f32>,
    next_sample: u64,
}

impl VadRechunker {
    pub(super) fn push(&mut self, pcm: PcmF32Mono) -> Result<Vec<VadInput>, ()> {
        if pcm.sample_rate_hz() != 16_000 || pcm.samples().len() != 960 {
            return Err(());
        }
        self.pending.extend_from_slice(pcm.samples());
        let mut frames = Vec::new();
        while self.pending.len() >= 512 {
            let samples = self.pending.drain(..512).collect();
            frames.push(VadInput {
                pcm: samples,
                start_sample: self.next_sample,
            });
            self.next_sample += 512;
        }
        Ok(frames)
    }

    pub(super) fn reset(&mut self) {
        self.pending.clear();
        self.next_sample = 0;
    }
}
