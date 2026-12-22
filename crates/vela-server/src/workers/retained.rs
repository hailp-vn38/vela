//! Shared ownership for native sessions retained between worker leases.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use super::NativeReadiness;

pub(in crate::workers) trait ResettableSession: Send {
    type Error;

    fn reset_retained(&mut self) -> Result<(), Self::Error>;
}

pub(in crate::workers) struct RetainedPool<S: ?Sized + ResettableSession> {
    sessions: Mutex<Vec<Box<S>>>,
    healthy: Arc<AtomicBool>,
    readiness: NativeReadiness,
    subsystem: &'static str,
    degraded_event: &'static str,
}

impl<S: ?Sized + ResettableSession> RetainedPool<S> {
    pub(in crate::workers) fn initialize(
        count: usize,
        mut open: impl FnMut() -> Result<Box<S>, S::Error>,
        mut warmup: impl FnMut(&mut S) -> Result<(), S::Error>,
        subsystem: &'static str,
        degraded_event: &'static str,
    ) -> Result<Arc<Self>, S::Error> {
        let mut sessions = Vec::with_capacity(count);
        let mut readiness = NativeReadiness::default();
        for _ in 0..count {
            let started = std::time::Instant::now();
            let mut session = open()?;
            readiness.initialization += started.elapsed();

            let started = std::time::Instant::now();
            warmup(session.as_mut())?;
            session.reset_retained()?;
            readiness.warmup += started.elapsed();
            sessions.push(session);
        }
        Ok(Arc::new(Self {
            sessions: Mutex::new(sessions),
            healthy: Arc::new(AtomicBool::new(true)),
            readiness,
            subsystem,
            degraded_event,
        }))
    }

    pub(in crate::workers) fn take(self: &Arc<Self>) -> Option<Retained<S>> {
        if !self.healthy.load(Ordering::Acquire) {
            return None;
        }
        let session = self
            .sessions
            .lock()
            .expect("retained session pool poisoned")
            .pop()?;
        Some(Retained {
            session: Some(session),
            pool: Arc::clone(self),
            reusable: true,
            reset: true,
        })
    }

    pub(in crate::workers) fn readiness(&self) -> NativeReadiness {
        self.readiness
    }

    pub(in crate::workers) fn health_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.healthy)
    }

    pub(in crate::workers) fn shutdown(&self) {
        let sessions = std::mem::take(
            &mut *self
                .sessions
                .lock()
                .expect("retained session pool poisoned"),
        );
        drop(sessions);
    }

    pub(in crate::workers) fn mark_unhealthy(&self) {
        self.healthy.store(false, Ordering::Release);
    }

    fn log_degraded(&self) {
        tracing::warn!(
            subsystem = self.subsystem,
            event = self.degraded_event,
            outcome = "failure",
            "Retained native session is not reusable and marked its pool unhealthy"
        );
    }
}

pub(in crate::workers) struct Retained<S: ?Sized + ResettableSession> {
    session: Option<Box<S>>,
    pool: Arc<RetainedPool<S>>,
    reusable: bool,
    reset: bool,
}

impl<S: ?Sized + ResettableSession> Retained<S> {
    pub(in crate::workers) fn session_mut(&mut self) -> &mut S {
        self.session
            .as_deref_mut()
            .expect("retained native session")
    }

    pub(in crate::workers) fn track<T, E>(&mut self, result: Result<T, E>) -> Result<T, E> {
        if result.is_err() {
            self.reusable = false;
            self.pool.mark_unhealthy();
        }
        result
    }

    pub(in crate::workers) fn mark_in_use(&mut self) {
        self.reset = false;
    }

    pub(in crate::workers) fn reset_session(&mut self) -> Result<(), S::Error> {
        let result = self.session_mut().reset_retained();
        self.reset = result.is_ok();
        self.track(result)
    }
}

impl<S: ?Sized + ResettableSession> Drop for Retained<S> {
    fn drop(&mut self) {
        let Some(mut session) = self.session.take() else {
            return;
        };
        if std::thread::panicking() {
            // The native state is unknown after a panic, so it is neither reset nor reused.
            self.reusable = false;
        } else if !self.reset && session.reset_retained().is_err() {
            self.reusable = false;
            self.pool.mark_unhealthy();
        }
        if self.reusable {
            self.pool
                .sessions
                .lock()
                .expect("retained session pool poisoned")
                .push(session);
        } else {
            self.pool.mark_unhealthy();
            self.pool.log_degraded();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    use crate::{
        audio::PcmF32Mono,
        providers::{
            AsrError, AsrEvent, AsrResult, AsrSession, VadError, VadInput, VadProbability,
            VadSession,
        },
    };

    use super::RetainedPool;

    #[test]
    fn readiness_separates_session_open_from_warmup_and_reset() {
        let pool = RetainedPool::<dyn AsrSession>::initialize(
            1,
            || {
                std::thread::sleep(Duration::from_millis(2));
                Ok(Box::new(AsrSessionFixture(0)) as Box<dyn AsrSession>)
            },
            |session| {
                std::thread::sleep(Duration::from_millis(20));
                session.finish()?;
                Ok(())
            },
            "voice.asr",
            "asr_session_pool_degraded",
        )
        .unwrap();

        let readiness = pool.readiness();
        assert!(readiness.initialization >= Duration::from_millis(1));
        assert!(readiness.warmup >= Duration::from_millis(15));
        assert!(readiness.warmup > readiness.initialization);
    }

    struct AsrSessionFixture(usize);

    impl AsrSession for AsrSessionFixture {
        fn push_pcm(&mut self, _: &PcmF32Mono) -> Result<Vec<AsrEvent>, AsrError> {
            Ok(Vec::new())
        }

        fn finish(&mut self) -> Result<AsrResult, AsrError> {
            Ok(AsrResult::new(""))
        }

        fn cancel(&mut self) {}

        fn reset(&mut self) -> Result<(), AsrError> {
            self.0 += 1;
            if self.0 > 1 {
                Err(AsrError::Failed("fixture reset failure".into()))
            } else {
                Ok(())
            }
        }
    }

    struct VadSessionFixture(usize);

    impl VadSession for VadSessionFixture {
        fn push(&mut self, input: VadInput) -> Result<VadProbability, VadError> {
            Ok(VadProbability {
                start_sample: input.start_sample,
                end_sample: input.start_sample + 512,
                probability: 0.0,
            })
        }

        fn reset(&mut self) -> Result<(), VadError> {
            self.0 += 1;
            if self.0 > 1 {
                Err(VadError::Failed("fixture reset failure".into()))
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn reset_failure_marks_retained_asr_pool_unhealthy_without_replacement() {
        let pool = RetainedPool::<dyn AsrSession>::initialize(
            1,
            || Ok(Box::new(AsrSessionFixture(0)) as Box<dyn AsrSession>),
            |session| {
                session.push_pcm(&PcmF32Mono::new(vec![0.0; 16_000], 16_000))?;
                session.finish()?;
                Ok(())
            },
            "voice.asr",
            "asr_session_pool_degraded",
        )
        .unwrap();
        let mut session = pool.take().unwrap();
        session
            .push_pcm(&PcmF32Mono::new(vec![0.0; 960], 16_000))
            .unwrap();
        assert!(session.finish().is_err());
        drop(session);
        assert!(!pool.health_flag().load(Ordering::Acquire));
        assert!(pool.take().is_none());
    }

    #[test]
    fn reset_failure_marks_retained_vad_pool_unhealthy_without_replacement() {
        let pool = RetainedPool::<dyn VadSession>::initialize(
            1,
            || Ok(Box::new(VadSessionFixture(0)) as Box<dyn VadSession>),
            |session| {
                session.push(VadInput {
                    pcm: vec![0.0; 512],
                    start_sample: 0,
                })?;
                Ok(())
            },
            "voice.vad",
            "vad_session_pool_degraded",
        )
        .unwrap();
        let mut session = pool.take().unwrap();
        assert!(session.close().is_err());
        drop(session);
        assert!(!pool.health_flag().load(Ordering::Acquire));
        assert!(pool.take().is_none());
    }
}
