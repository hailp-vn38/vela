//! The VAD capture cycle of one Voice Session in Auto or Realtime listening.
//!
//! One pinned VAD worker lease serves many capture cycles. A cycle is *armed* while PCM may be
//! pushed into it, and *pending* between a `Reset` command and its acknowledgement. Only events
//! from the current worker and the armed (or pending) cycle may change anything, so a late event
//! from a previous cycle or worker is recognisable and ignored. Onset pre-roll is retained here,
//! because it is only meaningful relative to the cycle's sample clock.
use super::retention::AutoPcmRetention;
use crate::{
    audio::{PcmF32Mono, VadBoundary, VadSegmenter, VadSegmenterConfig},
    workers::{
        VadCaptureCycleId, VadCommand, VadWorkerError, VadWorkerLease, VadWorkerRuntime,
        WorkerIdentity,
    },
};

pub(super) struct VadCapture {
    session: Option<(VadWorkerLease, WorkerIdentity)>,
    armed: Option<VadCaptureCycleId>,
    pending: Option<VadCaptureCycleId>,
    /// A `Reset` was admitted and its acknowledgement has not arrived.
    reset_pending: bool,
    next_cycle: u64,
    segmenter: VadSegmenter,
    retention: AutoPcmRetention,
    pre_roll_samples: u64,
}

impl VadCapture {
    pub(super) fn new(
        segmenter: VadSegmenterConfig,
        retention_capacity: usize,
        pre_roll_samples: u64,
    ) -> Self {
        Self {
            session: None,
            armed: None,
            pending: None,
            reset_pending: false,
            next_cycle: 1,
            segmenter: VadSegmenter::new(segmenter),
            retention: AutoPcmRetention::new(retention_capacity),
            pre_roll_samples,
        }
    }

    pub(super) fn is_open(&self) -> bool {
        self.session.is_some()
    }

    pub(super) fn lease(&self) -> Option<VadWorkerLease> {
        self.session.as_ref().map(|(lease, _)| *lease)
    }

    pub(super) fn reset_pending(&self) -> bool {
        self.reset_pending
    }

    /// A worker was opened for this session: its first cycle is armed at once.
    pub(super) fn opened(&mut self, lease: VadWorkerLease, identity: WorkerIdentity) {
        self.session = Some((lease, identity));
        self.armed = Some(self.allocate_cycle());
    }

    /// The worker acknowledged its close, or capture was turned off.
    pub(super) fn closed(&mut self) {
        self.session = None;
    }

    /// Where PCM may go now: the lease and the armed cycle, unless a reset is outstanding.
    pub(super) fn armed(&self) -> Option<(VadWorkerLease, VadCaptureCycleId)> {
        if self.reset_pending {
            return None;
        }
        Some((self.lease()?, self.armed?))
    }

    /// Keeps the PCM a later onset may reach back into.
    pub(super) fn retain(&mut self, pcm: &PcmF32Mono) {
        self.retention.push(pcm);
    }

    /// The utterance from `start_sample` minus the configured pre-roll, or `None` when that range
    /// is no longer (or not yet) retained.
    pub(super) fn retained_from(&self, start_sample: u64) -> Option<PcmF32Mono> {
        self.retention
            .range(start_sample.saturating_sub(self.pre_roll_samples))
    }

    pub(super) fn observe(
        &mut self,
        probability: crate::providers::VadProbability,
    ) -> Result<Option<VadBoundary>, crate::audio::VadSegmenterError> {
        self.segmenter.observe(probability)
    }

    /// Forgets retained PCM only; the segmenter keeps its state.
    pub(super) fn drop_retained(&mut self) {
        self.retention.reset();
    }

    /// Forgets the utterance in progress: retained PCM and segmenter state.
    pub(super) fn clear_utterance(&mut self) {
        self.retention.reset();
        self.segmenter.reset();
    }

    /// Leaves every cycle: nothing is armed or pending, and no reset is outstanding. The worker
    /// lease, if any, is untouched.
    pub(super) fn disarm(&mut self) {
        self.reset_pending = false;
        self.armed = None;
        self.pending = None;
        self.clear_utterance();
    }

    /// Forgets an outstanding reset without waiting for it, on a terminal path.
    pub(super) fn abandon_reset(&mut self) {
        self.reset_pending = false;
    }

    /// Starts the next cycle on the same worker: the armed cycle ends now and the new one is armed
    /// once the worker acknowledges the reset.
    pub(super) fn reset(
        &mut self,
        lease: VadWorkerLease,
        runtime: &VadWorkerRuntime,
    ) -> Result<(), VadWorkerError> {
        let cycle = self.allocate_cycle();
        self.armed = None;
        self.pending = Some(cycle);
        runtime.send(lease, VadCommand::Reset { cycle })?;
        self.reset_pending = true;
        Ok(())
    }

    pub(super) fn is_current_worker(&self, identity: &WorkerIdentity) -> bool {
        self.session
            .as_ref()
            .is_some_and(|(_, active)| active == identity)
    }

    pub(super) fn is_armed_cycle(
        &self,
        identity: &WorkerIdentity,
        cycle: VadCaptureCycleId,
    ) -> bool {
        self.is_current_worker(identity) && self.armed == Some(cycle)
    }

    /// Whether a `ResetDone` acknowledges this session's pending reset. Anything else is a late
    /// event of an earlier cycle or worker.
    pub(super) fn acknowledges_reset(
        &self,
        identity: &WorkerIdentity,
        cycle: VadCaptureCycleId,
    ) -> bool {
        self.is_current_worker(identity) && self.pending == Some(cycle)
    }

    /// Arms the acknowledged cycle; see [`Self::acknowledges_reset`].
    pub(super) fn complete_reset(&mut self, cycle: VadCaptureCycleId) {
        self.reset_pending = false;
        self.armed = Some(cycle);
        self.pending = None;
        self.clear_utterance();
    }

    /// A Template switch moved this session onto another VAD runtime and closed the old lease:
    /// nothing armed or pending on it can complete. The cycle counter keeps counting, so an
    /// identifier is never reused within the session.
    pub(super) fn forget_worker(&mut self) {
        self.session = None;
        self.armed = None;
        self.pending = None;
    }

    /// Installs the segmenter, retention bound and pre-roll of the Template now active.
    pub(super) fn reconfigure(
        &mut self,
        segmenter: VadSegmenterConfig,
        retention_capacity: usize,
        pre_roll_samples: u64,
    ) {
        self.segmenter = VadSegmenter::new(segmenter);
        self.retention = AutoPcmRetention::new(retention_capacity);
        self.pre_roll_samples = pre_roll_samples;
    }

    fn allocate_cycle(&mut self) -> VadCaptureCycleId {
        let cycle = VadCaptureCycleId::new(self.next_cycle);
        self.next_cycle = self.next_cycle.saturating_add(1);
        cycle
    }

    #[cfg(test)]
    pub(super) fn pre_roll_samples(&self) -> u64 {
        self.pre_roll_samples
    }

    #[cfg(test)]
    pub(super) fn session_for_test(&mut self) -> &mut Option<(VadWorkerLease, WorkerIdentity)> {
        &mut self.session
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workers::{VadWorkerRuntime, WorkerRuntimeConfig};

    fn capture() -> VadCapture {
        VadCapture::new(VadSegmenterConfig::default(), 16_000, 4_800)
    }

    fn runtime() -> VadWorkerRuntime {
        VadWorkerRuntime::on_demand(
            std::sync::Arc::new(crate::providers::vad::UnavailableVad),
            WorkerRuntimeConfig::default(),
        )
        .expect("valid test worker runtime configuration")
    }

    #[test]
    fn nothing_is_armed_before_a_worker_opens() {
        let vad = capture();
        assert!(!vad.is_open());
        assert!(vad.armed().is_none());
    }

    #[test]
    fn a_reset_disarms_until_its_own_cycle_is_acknowledged() {
        let runtime = runtime();
        let _events = runtime.register_session("s1");
        let identity = WorkerIdentity::new("s1", 0, 1);
        let lease = runtime.open(identity.clone()).expect("open");
        let mut vad = capture();
        vad.opened(lease, identity.clone());
        let (_, first) = vad.armed().expect("armed at open");

        vad.reset(lease, &runtime).expect("reset admitted");
        assert!(vad.reset_pending());
        assert!(vad.armed().is_none());
        assert!(!vad.is_armed_cycle(&identity, first));
        assert!(
            !vad.acknowledges_reset(&identity, first),
            "an old cycle never re-arms"
        );

        let next = VadCaptureCycleId::new(2);
        let other = WorkerIdentity::new("s1", 0, 2);
        assert!(
            !vad.acknowledges_reset(&other, next),
            "another worker never re-arms"
        );
        assert!(vad.acknowledges_reset(&identity, next));
        vad.complete_reset(next);
        assert!(!vad.reset_pending());
        assert_eq!(vad.armed(), Some((lease, next)));
    }

    #[test]
    fn retained_pcm_reaches_back_by_the_pre_roll() {
        let mut vad = capture();
        vad.retain(&PcmF32Mono::from_samples(vec![0.0; 9_600]));
        assert_eq!(
            vad.retained_from(6_400).expect("in range").samples().len(),
            8_000
        );
        assert_eq!(
            vad.retained_from(1_000).expect("clamped").samples().len(),
            9_600
        );
        assert!(
            vad.retained_from(20_000).is_none(),
            "an onset not yet received"
        );
        vad.drop_retained();
        assert!(
            vad.retained_from(9_600).is_none(),
            "nothing retained after a drop"
        );
    }
}
