use crate::providers::config_catalog::ProviderRef;
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashMap},
    future::Future,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime},
};
use tokio::sync::watch;

mod gateway_catalog;
mod production;
mod scheduler;

pub(crate) use production::ProductionProber;
pub(crate) use scheduler::{ProviderHealthScheduler, sync_catalog_now};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HealthStatus {
    Up,
    Degraded,
    Down,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HealthReason {
    Ok,
    Disabled,
    Unauthorized,
    RateLimited,
    Unreachable,
    Timeout,
    UpstreamError,
    RuntimeFailed,
    RuntimeNotLoaded,
    ProbeUnsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HealthSource {
    Probe,
    Traffic,
    Manual,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct HealthEntry {
    pub provider: ProviderRef,
    pub status: HealthStatus,
    pub reason: HealthReason,
    #[serde(with = "system_time_serde")]
    pub checked_at: Option<SystemTime>,
    pub latency_ms: Option<u32>,
    pub consecutive_failures: u8,
    pub source: HealthSource,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct HealthSnapshot {
    pub entries: BTreeMap<String, HealthEntry>,
    #[serde(with = "system_time_serde::required")]
    pub generated_at: SystemTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HealthSignalKind {
    Success,
    Unauthorized,
    RateLimited,
    Unreachable,
    Timeout,
    UpstreamError,
    Rejected,
    RuntimeFailed,
    RuntimeNotLoaded,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HealthSignal {
    pub kind: HealthSignalKind,
    pub latency_ms: Option<u32>,
    pub detail: Option<String>,
}

impl HealthSignal {
    pub(crate) fn success(latency_ms: Option<u32>) -> Self {
        Self {
            kind: HealthSignalKind::Success,
            latency_ms,
            detail: None,
        }
    }

    pub(crate) fn failure(kind: HealthSignalKind, detail: Option<String>) -> Self {
        Self {
            kind,
            latency_ms: None,
            detail,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ProbeOutcome {
    Success {
        latency_ms: Option<u32>,
        detail: Option<String>,
    },
    Failure {
        kind: HealthSignalKind,
        latency_ms: Option<u32>,
        detail: Option<String>,
    },
    Unsupported {
        detail: Option<String>,
    },
}

pub(crate) trait Prober: Send + Sync {
    fn probe<'a>(
        &'a self,
        provider: &'a ProviderRef,
    ) -> Pin<Box<dyn Future<Output = ProbeOutcome> + Send + 'a>>;
}

pub(crate) trait Clock: Send + Sync {
    fn now(&self) -> SystemTime;
}

struct SystemClock;
impl Clock for SystemClock {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}

#[cfg(test)]
struct UnsupportedProber;
#[cfg(test)]
impl Prober for UnsupportedProber {
    fn probe<'a>(
        &'a self,
        _provider: &'a ProviderRef,
    ) -> Pin<Box<dyn Future<Output = ProbeOutcome> + Send + 'a>> {
        Box::pin(async { ProbeOutcome::Unsupported { detail: None } })
    }
}

struct HealthInner {
    prober: Arc<dyn Prober>,
    clock: Arc<dyn Clock>,
    timeout: Duration,
    state: Mutex<HealthSnapshot>,
    updates: watch::Sender<Arc<HealthSnapshot>>,
    viewers: AtomicUsize,
    viewer_updates: watch::Sender<u64>,
    in_flight: Mutex<HashMap<String, watch::Receiver<Option<HealthEntry>>>>,
}

#[derive(Clone)]
pub(crate) struct ProviderHealth(Arc<HealthInner>);

impl ProviderHealth {
    pub(crate) fn new(prober: Arc<dyn Prober>) -> Self {
        Self::with_clock_and_timeout(prober, Arc::new(SystemClock), Duration::from_secs(10))
    }

    #[cfg(test)]
    pub(crate) fn unavailable() -> Self {
        Self::new(Arc::new(UnsupportedProber))
    }

    pub(crate) fn with_clock_and_timeout(
        prober: Arc<dyn Prober>,
        clock: Arc<dyn Clock>,
        timeout: Duration,
    ) -> Self {
        let initial = Arc::new(HealthSnapshot {
            entries: BTreeMap::new(),
            generated_at: clock.now(),
        });
        let (updates, _) = watch::channel(initial);
        let (viewer_updates, _) = watch::channel(0);
        Self(Arc::new(HealthInner {
            prober,
            clock,
            timeout,
            state: Mutex::new(HealthSnapshot {
                entries: BTreeMap::new(),
                generated_at: SystemTime::UNIX_EPOCH,
            }),
            updates,
            viewers: AtomicUsize::new(0),
            viewer_updates,
            in_flight: Mutex::new(HashMap::new()),
        }))
    }

    pub(crate) fn snapshot(&self) -> watch::Receiver<Arc<HealthSnapshot>> {
        self.0.updates.subscribe()
    }

    /// Reports how many System Live observers are currently watching provider health.
    /// The scheduler uses this to decide whether an unused provider may be probed lazily.
    pub(crate) fn set_viewers(&self, count: usize) {
        self.0.viewers.store(count, Ordering::Release);
        self.0
            .viewer_updates
            .send_modify(|revision| *revision = revision.wrapping_add(1));
    }

    pub(crate) fn viewers(&self) -> usize {
        self.0.viewers.load(Ordering::Acquire)
    }

    pub(crate) fn subscribe_viewers(&self) -> watch::Receiver<u64> {
        self.0.viewer_updates.subscribe()
    }

    pub(crate) async fn check_now(&self, provider: &ProviderRef) -> HealthEntry {
        self.check_with_source(provider, HealthSource::Manual, self.0.timeout)
            .await
    }

    pub(crate) async fn probe(&self, provider: &ProviderRef, timeout: Duration) -> HealthEntry {
        self.check_with_source(provider, HealthSource::Probe, timeout)
            .await
    }

    async fn check_with_source(
        &self,
        provider: &ProviderRef,
        source: HealthSource,
        timeout: Duration,
    ) -> HealthEntry {
        let key = provider.public_key();
        if let Some(entry) = self.current_entry(&key)
            && entry.reason == HealthReason::Disabled
        {
            return entry;
        }

        let (receiver, leader) = {
            let mut in_flight = self
                .0
                .in_flight
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(receiver) = in_flight.get(&key) {
                (receiver.clone(), false)
            } else {
                let (sender, receiver) = watch::channel(None);
                in_flight.insert(key.clone(), receiver.clone());
                let health = self.clone();
                let provider = provider.clone();
                let task_key = key.clone();
                tokio::spawn(async move {
                    // Removes the single-flight slot even if the probe task panics or is aborted.
                    let _slot = InFlightSlot {
                        health: health.clone(),
                        key: task_key,
                    };
                    let outcome =
                        match tokio::time::timeout(timeout, health.0.prober.probe(&provider)).await
                        {
                            Ok(outcome) => outcome,
                            Err(_) => ProbeOutcome::Failure {
                                kind: HealthSignalKind::Timeout,
                                latency_ms: None,
                                detail: None,
                            },
                        };
                    let entry = health.apply_probe(&provider, outcome, source);
                    let _ = sender.send(Some(entry));
                });
                (receiver, true)
            }
        };
        let _ = leader;
        let mut receiver = receiver;
        loop {
            if let Some(entry) = receiver.borrow().clone() {
                return entry;
            }
            if receiver.changed().await.is_err() {
                return self
                    .current_entry(&key)
                    .unwrap_or_else(|| self.unknown_entry(provider));
            }
        }
    }

    pub(crate) fn observe(&self, provider: &ProviderRef, signal: HealthSignal) {
        let source = HealthSource::Traffic;
        self.apply_signal(provider, signal, source);
    }

    /// Records the outcome of an Admin manual test so the Ping status reflects it.
    pub(crate) fn observe_manual(&self, provider: &ProviderRef, signal: HealthSignal) {
        self.apply_signal(provider, signal, HealthSource::Manual);
    }

    pub(crate) fn sync_catalog(&self, providers: Vec<(ProviderRef, bool)>) {
        let now = self.0.clock.now();
        let mut state = self.0.state.lock().expect("provider health mutex poisoned");
        let mut entries = BTreeMap::new();
        for (provider, enabled) in providers {
            let key = provider.public_key();
            let mut entry = state
                .entries
                .get(&key)
                .cloned()
                .unwrap_or_else(|| self.unknown_entry(&provider));
            entry.provider = provider;
            if !enabled {
                let already_disabled =
                    entry.status == HealthStatus::Unknown && entry.reason == HealthReason::Disabled;
                entry.status = HealthStatus::Unknown;
                entry.reason = HealthReason::Disabled;
                if !already_disabled {
                    entry.checked_at = Some(now);
                }
                entry.latency_ms = None;
                entry.consecutive_failures = 0;
                entry.detail = None;
            } else if entry.reason == HealthReason::Disabled {
                entry.status = HealthStatus::Unknown;
                entry.reason = HealthReason::ProbeUnsupported;
                entry.checked_at = None;
                entry.consecutive_failures = 0;
            }
            entries.insert(key, entry);
        }
        if entries == state.entries {
            return;
        }
        state.entries = entries;
        state.generated_at = now;
        self.publish_locked(&state);
    }

    fn apply_probe(
        &self,
        provider: &ProviderRef,
        outcome: ProbeOutcome,
        source: HealthSource,
    ) -> HealthEntry {
        match outcome {
            ProbeOutcome::Success { latency_ms, detail } => self.apply_signal(
                provider,
                HealthSignal {
                    kind: HealthSignalKind::Success,
                    latency_ms,
                    detail,
                },
                source,
            ),
            ProbeOutcome::Failure {
                kind,
                latency_ms,
                detail,
            } => self.apply_signal(
                provider,
                HealthSignal {
                    kind,
                    latency_ms,
                    detail,
                },
                source,
            ),
            ProbeOutcome::Unsupported { detail } => {
                let now = self.0.clock.now();
                let key = provider.public_key();
                let mut state = self.0.state.lock().expect("provider health mutex poisoned");
                let mut entry = state
                    .entries
                    .get(&key)
                    .cloned()
                    .unwrap_or_else(|| self.unknown_entry(provider));
                if entry.source == HealthSource::Traffic
                    && entry.checked_at.is_some()
                    && entry.reason != HealthReason::Disabled
                {
                    // A provider without a probe is only ever updated by real traffic.
                    return entry;
                }
                entry.status = HealthStatus::Unknown;
                entry.reason = HealthReason::ProbeUnsupported;
                entry.checked_at = Some(now);
                entry.latency_ms = None;
                entry.source = source;
                entry.detail = sanitize_detail(detail);
                state.entries.insert(key, entry.clone());
                state.generated_at = now;
                self.publish_locked(&state);
                entry
            }
        }
    }

    fn apply_signal(
        &self,
        provider: &ProviderRef,
        signal: HealthSignal,
        source: HealthSource,
    ) -> HealthEntry {
        if signal.kind == HealthSignalKind::Rejected {
            return self
                .current_entry(&provider.public_key())
                .unwrap_or_else(|| self.unknown_entry(provider));
        }
        let now = self.0.clock.now();
        let key = provider.public_key();
        let mut state = self.0.state.lock().expect("provider health mutex poisoned");
        let mut entry = state
            .entries
            .get(&key)
            .cloned()
            .unwrap_or_else(|| self.unknown_entry(provider));
        if entry.reason == HealthReason::Disabled {
            return entry;
        }
        entry.provider = provider.clone();
        entry.checked_at = Some(now);
        entry.source = source;
        entry.latency_ms = signal.latency_ms;
        entry.detail = sanitize_detail(signal.detail);
        match signal.kind {
            HealthSignalKind::Success => {
                entry.status = HealthStatus::Up;
                entry.reason = HealthReason::Ok;
                entry.consecutive_failures = 0;
            }
            HealthSignalKind::Unauthorized => {
                entry.status = HealthStatus::Down;
                entry.reason = HealthReason::Unauthorized;
                entry.consecutive_failures = entry.consecutive_failures.saturating_add(1);
            }
            HealthSignalKind::RateLimited => {
                entry.status = HealthStatus::Degraded;
                entry.reason = HealthReason::RateLimited;
                // Throttling is not an outage: it never advances the Down escalation chain.
            }
            HealthSignalKind::Unreachable
            | HealthSignalKind::Timeout
            | HealthSignalKind::UpstreamError => {
                entry.consecutive_failures = entry.consecutive_failures.saturating_add(1);
                entry.status = if entry.consecutive_failures >= 2 {
                    HealthStatus::Down
                } else {
                    HealthStatus::Degraded
                };
                entry.reason = match signal.kind {
                    HealthSignalKind::Unreachable => HealthReason::Unreachable,
                    HealthSignalKind::Timeout => HealthReason::Timeout,
                    _ => HealthReason::UpstreamError,
                };
            }
            HealthSignalKind::RuntimeFailed => {
                entry.status = HealthStatus::Down;
                entry.reason = HealthReason::RuntimeFailed;
                entry.consecutive_failures = entry.consecutive_failures.saturating_add(1);
            }
            HealthSignalKind::RuntimeNotLoaded => {
                entry.status = HealthStatus::Unknown;
                entry.reason = HealthReason::RuntimeNotLoaded;
                entry.consecutive_failures = 0;
            }
            _ => unreachable!("ignored signal kinds returned above"),
        }
        state.entries.insert(key, entry.clone());
        state.generated_at = now;
        self.publish_locked(&state);
        entry
    }

    fn current_entry(&self, key: &str) -> Option<HealthEntry> {
        self.0.state.lock().ok()?.entries.get(key).cloned()
    }

    fn unknown_entry(&self, provider: &ProviderRef) -> HealthEntry {
        HealthEntry {
            provider: provider.clone(),
            status: HealthStatus::Unknown,
            reason: HealthReason::ProbeUnsupported,
            checked_at: None,
            latency_ms: None,
            consecutive_failures: 0,
            source: HealthSource::Probe,
            detail: None,
        }
    }

    fn publish_locked(&self, state: &HealthSnapshot) {
        self.0.updates.send_replace(Arc::new(state.clone()));
    }
}

struct InFlightSlot {
    health: ProviderHealth,
    key: String,
}

impl Drop for InFlightSlot {
    fn drop(&mut self) {
        self.health
            .0
            .in_flight
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.key);
    }
}

fn sanitize_detail(detail: Option<String>) -> Option<String> {
    let mut text = detail?.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut search_from = 0;
    while let Some(relative) = text[search_from..].to_ascii_lowercase().find("bearer ") {
        let start = search_from + relative + "bearer ".len();
        let end = text[start..]
            .find(char::is_whitespace)
            .map(|n| start + n)
            .unwrap_or(text.len());
        text.replace_range(start..end, "[redacted]");
        search_from = start + "[redacted]".len();
    }
    for scheme in ["http://", "https://"] {
        while let Some(index) = text.to_ascii_lowercase().find(scheme) {
            let end = text[index..]
                .find(char::is_whitespace)
                .map(|n| index + n)
                .unwrap_or(text.len());
            text.replace_range(index..end, "[url]");
        }
    }
    let lower = text.to_ascii_lowercase();
    for marker in [
        "api_key=",
        "apikey=",
        "access_token=",
        "token=",
        "secret=",
        "password=",
    ] {
        let mut search_from = 0;
        while let Some(relative) = lower[search_from..].find(marker) {
            let start = search_from + relative + marker.len();
            let end = text[start..]
                .find(['&', ';', ' ', ',', '\n'])
                .map(|n| start + n)
                .unwrap_or(text.len());
            text.replace_range(start..end, "[redacted]");
            search_from = start + "[redacted]".len();
            if search_from >= text.len() {
                break;
            }
        }
    }
    if text.len() > 200 {
        let mut end = 200;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    (!text.is_empty()).then_some(text)
}

mod system_time_serde {
    use serde::{Serialize, Serializer};
    use std::time::{SystemTime, UNIX_EPOCH};

    pub fn serialize<S: Serializer>(
        value: &Option<SystemTime>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value
            .map(|time| {
                time.duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64
            })
            .serialize(serializer)
    }
    pub mod required {
        use super::*;
        pub fn serialize<S: Serializer>(
            value: &SystemTime,
            serializer: S,
        ) -> Result<S::Ok, S::Error> {
            value
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
                .serialize(serializer)
        }
    }
}

#[cfg(test)]
mod tests;
