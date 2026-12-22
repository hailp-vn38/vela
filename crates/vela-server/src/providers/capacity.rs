//! Single owner of provider capacity sizing.
//!
//! Every caller that needs "how wide is this kind of provider" asks here: the startup loader,
//! the runtime manager's materializer, the deterministic test catalog and config validation.
//! The plan maps a provider kind to its logical quota, its process-wide quota, its native pool
//! width and its worker runtime settings. It also checks the configuration against the host,
//! so an oversubscribed deployment is reported once at startup instead of showing up as latency.

use std::{fmt, time::Duration};

use crate::{
    config::{AppConfig, OnnxRuntimeConfig, TtsReplicaPolicy},
    services::provider_runtime::PhysicalCapacity,
    workers::{ProviderRuntimeAdmission, WorkerRuntimeConfig},
};

/// Capacity permanently reserved for Voice work in every provider quota.
pub const VOICE_RESERVED_CAPACITY: usize = 1;

/// Provider kinds that own capacity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapacityKind {
    Vad,
    Asr,
    Llm,
    Tts,
    Speaker,
}

impl CapacityKind {
    /// Parses the provider kind stored on a desired provider row.
    pub fn parse(kind: &str) -> Option<Self> {
        match kind {
            "vad" => Some(Self::Vad),
            "asr" => Some(Self::Asr),
            "llm" => Some(Self::Llm),
            "tts" => Some(Self::Tts),
            "speaker" => Some(Self::Speaker),
            _ => None,
        }
    }
}

/// Provider kinds that run on a native worker pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkerPool {
    Vad,
    Asr,
    Tts,
}

/// Hardware the deployment runs on. Tests pass a fixed value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostBudget {
    pub cores: usize,
}

impl HostBudget {
    /// Reads the parallelism the OS grants this process once; one core when it cannot be read.
    pub fn detect() -> Self {
        static CORES: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        Self {
            cores: *CORES
                .get_or_init(|| std::thread::available_parallelism().map_or(1, usize::from)),
        }
    }
}

/// Lowers the ONNX threads of every local adapter that `config_text` leaves unset to half the
/// host's cores, so ASR and TTS can run at the same time. Never raises a default, and never
/// touches a value the operator wrote.
pub(crate) fn fit_onnx_threads(onnx: &mut OnnxRuntimeConfig, config_text: &str, host: HostBudget) {
    let root = toml::from_str::<toml::Table>(config_text).unwrap_or_default();
    let written = root
        .get("runtime")
        .and_then(|runtime| runtime.get("onnx")?.get("threads")?.as_table());
    let limit = i32::try_from(host.cores / 2).unwrap_or(i32::MAX).max(1);
    for (adapter, default) in crate::providers::local_default_thread_map() {
        if !written.is_some_and(|written| written.contains_key(&adapter)) {
            onnx.threads.insert(adapter, default.min(limit));
        }
    }
    tracing::info!(
        event = "onnx_threads_selected",
        cores = host.cores,
        threads = ?onnx.threads,
        "ONNX threads selected for this host"
    );
}

/// A configuration that runs, but not the way the operator probably intends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CapacityWarning {
    /// TTS keeps more resident native workers than the process-wide TTS quota can ever use.
    TtsPoolExceedsConcurrency { pool: usize, concurrency: usize },
    /// Inference API is on, but Voice's reserved slot leaves `/v1` fewer than two LLM slots.
    InferenceApiConcurrency { llm_concurrency: usize },
}

impl fmt::Display for CapacityWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TtsPoolExceedsConcurrency { pool, concurrency } => write!(
                f,
                "workers.tts.max_workers = {pool} keeps resident workers that \
                 limits.tts_concurrency = {concurrency} never admits"
            ),
            Self::InferenceApiConcurrency { llm_concurrency } => write!(
                f,
                "api.inference_api_enabled is on but limits.llm_concurrency = {llm_concurrency}: \
                 /v1 can run {} stream(s) at a time across all gateway models, and Voice keeps one slot",
                llm_concurrency.saturating_sub(1)
            ),
        }
    }
}

/// Largest shared ONNX Runtime pool, matching the per-adapter thread bound.
const MAX_SHARED_POOL_THREADS: usize = 128;
const MAX_VOICE_ADMISSION_WAIT_MS: u64 = 10_000;

/// A configuration in which some pool cannot run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CapacityError {
    #[error("VAD/ASR/TTS worker capacities and timeouts must be positive")]
    Workers,
    #[error("runtime.onnx.shared_pool_threads must be in 1..=128")]
    SharedPoolThreads,
    #[error("limits.voice_admission_wait_ms must be at most {MAX_VOICE_ADMISSION_WAIT_MS}")]
    VoiceAdmissionWait,
}

/// Capacity sizing resolved from one configuration on one host.
#[derive(Clone, Debug)]
pub struct CapacityPlan {
    vad: WorkerRuntimeConfig,
    asr: WorkerRuntimeConfig,
    tts: WorkerRuntimeConfig,
    llm_concurrency: usize,
    inference_api_enabled: bool,
    tts_concurrency: usize,
    voice_admission_wait_ms: u64,
    tts_replicas: TtsReplicaPolicy,
    onnx: OnnxRuntimeConfig,
    host: HostBudget,
}

impl CapacityPlan {
    /// Copies the sizing out of `config` for this host. Never fails, so callers that build
    /// runtimes keep their own error paths; `validate` reports an unusable configuration.
    pub fn new(config: &AppConfig) -> Self {
        Self::for_host(config, HostBudget::detect())
    }

    /// Same as `new`, for a given host.
    pub fn for_host(config: &AppConfig, host: HostBudget) -> Self {
        let workers = &config.workers;
        let vad = WorkerRuntimeConfig {
            max_workers: workers.vad.max_workers,
            voice_reserved_capacity: VOICE_RESERVED_CAPACITY,
            command_capacity: workers.vad.command_queue_capacity,
            final_timeout: Duration::from_millis(workers.vad.reset_timeout_ms),
            cleanup_grace: Duration::from_millis(workers.vad.cleanup_grace_ms),
        };
        let asr = WorkerRuntimeConfig {
            max_workers: workers.asr.max_workers,
            voice_reserved_capacity: VOICE_RESERVED_CAPACITY,
            command_capacity: workers.asr.command_queue_capacity,
            final_timeout: Duration::from_millis(workers.asr.final_timeout_ms),
            cleanup_grace: Duration::from_millis(workers.asr.cleanup_grace_ms),
        };
        let tts = WorkerRuntimeConfig {
            max_workers: workers.tts.max_workers,
            voice_reserved_capacity: VOICE_RESERVED_CAPACITY,
            command_capacity: workers.tts.command_queue_capacity,
            final_timeout: Duration::from_millis(config.tts.timeout_ms),
            cleanup_grace: Duration::from_millis(workers.tts.cleanup_grace_ms),
        };
        Self {
            vad,
            asr,
            tts,
            llm_concurrency: config.limits.llm_concurrency,
            inference_api_enabled: config.api.enabled && config.api.inference_api_enabled,
            tts_concurrency: config.limits.tts_concurrency,
            voice_admission_wait_ms: config.limits.voice_admission_wait_ms,
            tts_replicas: workers.tts.replicas,
            onnx: config.runtime.onnx.clone(),
            host,
        }
    }

    /// Rejects a configuration in which some worker pool cannot run.
    pub fn validate(&self) -> Result<(), CapacityError> {
        let usable = |worker: &WorkerRuntimeConfig, timeouts_positive: bool| {
            worker.max_workers > 0 && worker.command_capacity > 0 && timeouts_positive
        };
        let positive = |duration: Duration| !duration.is_zero();
        let ok = usable(
            &self.vad,
            positive(self.vad.final_timeout) && positive(self.vad.cleanup_grace),
        ) && usable(
            &self.asr,
            positive(self.asr.final_timeout) && positive(self.asr.cleanup_grace),
        ) && usable(&self.tts, positive(self.tts.cleanup_grace));
        if !ok {
            return Err(CapacityError::Workers);
        }
        if self
            .onnx
            .shared_pool_threads
            .is_some_and(|threads| !(1..=MAX_SHARED_POOL_THREADS).contains(&threads))
        {
            return Err(CapacityError::SharedPoolThreads);
        }
        if self.voice_admission_wait_ms > MAX_VOICE_ADMISSION_WAIT_MS {
            return Err(CapacityError::VoiceAdmissionWait);
        }
        Ok(())
    }

    /// Maximum time Voice operations may wait for provider capacity; `None` preserves fail-fast.
    pub fn voice_admission_wait(&self) -> Option<Duration> {
        (self.voice_admission_wait_ms > 0)
            .then(|| Duration::from_millis(self.voice_admission_wait_ms))
    }

    /// Concurrent work one provider of `kind` admits.
    pub fn logical(&self, kind: CapacityKind) -> usize {
        match kind {
            CapacityKind::Vad => self.vad.max_workers,
            CapacityKind::Asr => self.asr.max_workers,
            CapacityKind::Tts => self.tts.max_workers,
            CapacityKind::Llm => self.llm_concurrency,
            CapacityKind::Speaker => 1,
        }
    }

    /// Concurrent work every provider of `kind` admits together.
    pub fn global(&self, kind: CapacityKind) -> usize {
        match kind {
            CapacityKind::Tts => self.tts_concurrency,
            other => self.logical(other),
        }
    }

    /// Native pool width of one provider of `kind` running `adapter`, which declares `physical`.
    ///
    /// A fixed replica count always wins. Otherwise the pool follows the logical capacity, except
    /// that a local TTS adapter under `TtsReplicaPolicy::HostBudget` keeps no more sessions than
    /// the host's cores can run at the adapter's thread count. VAD and ASR never shrink: a Voice
    /// Session pins its worker for the whole stream, so a narrower pool would refuse sessions.
    pub fn physical(&self, kind: CapacityKind, adapter: &str, physical: PhysicalCapacity) -> usize {
        let logical = self.logical(kind);
        let width = physical.resolve(logical);
        if physical != PhysicalCapacity::FollowsLogicalCapacity
            || kind != CapacityKind::Tts
            || self.tts_replicas != TtsReplicaPolicy::HostBudget
        {
            return width;
        }
        match self.local_threads(adapter) {
            Some(threads) => width.min((self.host.cores / threads).max(1)),
            None => width,
        }
    }

    /// Admission for one provider of `kind` when no runtime manager supplies a shared quota.
    pub fn admission(&self, kind: CapacityKind) -> ProviderRuntimeAdmission {
        ProviderRuntimeAdmission::new(self.logical(kind), VOICE_RESERVED_CAPACITY)
    }

    /// Worker runtime settings for `pool`. `physical` overrides the pool width when the native
    /// topology is already resolved.
    pub fn worker(&self, pool: WorkerPool, physical: Option<usize>) -> WorkerRuntimeConfig {
        let mut worker = match pool {
            WorkerPool::Vad => self.vad.clone(),
            WorkerPool::Asr => self.asr.clone(),
            WorkerPool::Tts => self.tts.clone(),
        };
        if let Some(width) = physical {
            worker.max_workers = width;
        }
        worker
    }

    /// Configurations that run but waste resources on this host.
    pub fn warnings(&self) -> Vec<CapacityWarning> {
        let mut warnings = Vec::new();
        if self.tts.max_workers > self.tts_concurrency {
            warnings.push(CapacityWarning::TtsPoolExceedsConcurrency {
                pool: self.tts.max_workers,
                concurrency: self.tts_concurrency,
            });
        }
        if self.inference_api_enabled && self.llm_concurrency < 3 {
            warnings.push(CapacityWarning::InferenceApiConcurrency {
                llm_concurrency: self.llm_concurrency,
            });
        }
        warnings
    }

    /// Logs every warning once.
    pub fn log_warnings(&self) {
        for warning in self.warnings() {
            tracing::warn!(subsystem = "provider_capacity", "{warning}");
        }
    }

    /// ONNX threads one session of a local `adapter` uses; `None` for remote adapters.
    fn local_threads(&self, adapter: &str) -> Option<usize> {
        crate::providers::local_default_threads(adapter)?;
        usize::try_from(self.onnx.threads_for(adapter))
            .ok()
            .filter(|threads| *threads > 0)
    }
}

#[cfg(test)]
mod tests;
