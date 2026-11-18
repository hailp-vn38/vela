use std::{
    collections::{HashMap, HashSet},
    future::Future,
    pin::Pin,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tokio::{task::JoinSet, time::Instant};
use tokio_util::sync::CancellationToken;

use crate::{
    config::AppConfig,
    database::Database,
    providers::{
        config_catalog::{ProviderOrigin, ProviderRef},
        deployment_provider_snapshot,
    },
    services::{
        llm_usage::LlmUsageLedger,
        provider::health::{HealthSnapshot, HealthSource, HealthStatus, ProviderHealth},
    },
};

const SCHEDULER_TICK: Duration = Duration::from_secs(30);
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_CONCURRENT_PROBES: usize = 4;
const DOWN_BACKOFF: [Duration; 4] = [
    Duration::from_secs(60),
    Duration::from_secs(120),
    Duration::from_secs(240),
    Duration::from_secs(300),
];

type ActiveRefs = Arc<dyn Fn() -> Vec<String> + Send + Sync + 'static>;

/// Runs bounded probe scheduling for one process. The task is stopped with RuntimeLifecycle.
pub(crate) struct ProviderHealthScheduler;

impl ProviderHealthScheduler {
    pub(crate) fn start(
        health: ProviderHealth,
        config: Arc<AppConfig>,
        database: Option<Arc<Database>>,
        ledger: Option<Arc<LlmUsageLedger>>,
        extra_active_refs: ActiveRefs,
        stopping: CancellationToken,
    ) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(SCHEDULER_TICK);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut viewers = health.subscribe_viewers();
            let mut due_at = HashMap::<String, Instant>::new();
            let mut last_traffic = HashMap::<String, SystemTime>::new();
            let semaphore = Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT_PROBES));

            loop {
                tokio::select! {
                    biased;
                    _ = stopping.cancelled() => break,
                    _ = viewers.changed() => {},
                    _ = ticker.tick() => {},
                }

                let (catalog, active) = match catalog_snapshot(
                    &config,
                    database.as_deref(),
                    ledger.as_deref(),
                    extra_active_refs(),
                )
                .await
                {
                    Ok(snapshot) => snapshot,
                    Err(()) => {
                        tracing::warn!(
                            event = "provider_health_catalog_refresh_failed",
                            "Provider Health catalog refresh failed"
                        );
                        continue;
                    }
                };
                health.sync_catalog(catalog.clone());
                if !config.provider_health.enabled {
                    continue;
                }
                let snapshot = health.snapshot();
                let health_snapshot: Arc<HealthSnapshot> = Arc::clone(&snapshot.borrow());
                let viewer_count = health.viewers();
                let now_system = SystemTime::now();
                let now = Instant::now();
                let stale_after = config
                    .provider_health
                    .stale_after()
                    .unwrap_or(Duration::from_secs(15 * 60));
                let used_interval = config
                    .provider_health
                    .used_interval()
                    .unwrap_or(Duration::from_secs(5 * 60));
                let mut due = Vec::new();

                for (provider, enabled) in catalog {
                    if !enabled {
                        continue;
                    }
                    let key = provider.public_key();
                    let entry = health_snapshot.entries.get(&key);
                    let used = active.contains(&key);
                    let mut traffic_changed = false;
                    if let Some(entry) = entry
                        && entry.source == HealthSource::Traffic
                        && let Some(checked_at) = entry.checked_at
                    {
                        let last_seen = last_traffic.entry(key.clone()).or_insert(UNIX_EPOCH);
                        if checked_at > *last_seen {
                            *last_seen = checked_at;
                            traffic_changed = true;
                            due_at.insert(
                                key.clone(),
                                now + jitter(used_interval, &provider, now_system),
                            );
                        }
                    }

                    if probe_eligible(
                        enabled,
                        used,
                        traffic_changed,
                        viewer_count,
                        entry,
                        now_system,
                        stale_after,
                    ) && used
                    {
                        let interval = probe_interval(entry, used_interval);
                        let scheduled = due_at.entry(key.clone()).or_insert(now);
                        if now >= *scheduled {
                            *scheduled = now + jitter(interval, &provider, now_system);
                            due.push(provider);
                        }
                    } else if probe_eligible(
                        enabled,
                        used,
                        traffic_changed,
                        viewer_count,
                        entry,
                        now_system,
                        stale_after,
                    ) {
                        let scheduled = due_at.entry(key.clone()).or_insert(now);
                        if now >= *scheduled {
                            *scheduled = now + jitter(stale_after, &provider, now_system);
                            due.push(provider);
                        }
                    }
                }

                let probed = due
                    .iter()
                    .map(|provider| provider.public_key())
                    .collect::<Vec<_>>();
                let mut tasks = JoinSet::new();
                for provider in due {
                    let health = health.clone();
                    let semaphore = Arc::clone(&semaphore);
                    tasks.spawn(async move {
                        let Ok(_permit) = semaphore.acquire_owned().await else {
                            return;
                        };
                        health.probe(&provider, PROBE_TIMEOUT).await;
                    });
                }
                let mut shutting_down = false;
                loop {
                    tokio::select! {
                        _ = stopping.cancelled() => {
                            shutting_down = true;
                            tasks.abort_all();
                            break;
                        }
                        joined = tasks.join_next() => {
                            if joined.is_none() {
                                break;
                            }
                        }
                    }
                }
                if shutting_down {
                    break;
                }

                // Reschedule from the fresh result so a provider that just went Down is
                // retried on the Down backoff instead of waiting out its previous interval.
                let fresh: Arc<HealthSnapshot> = Arc::clone(&health.snapshot().borrow());
                let after = Instant::now();
                let after_system = SystemTime::now();
                for key in probed {
                    let Some(entry) = fresh.entries.get(&key) else {
                        continue;
                    };
                    if active.contains(&key) {
                        let interval = probe_interval(Some(entry), used_interval);
                        due_at.insert(key, after + jitter(interval, &entry.provider, after_system));
                    }
                }
            }
        })
    }
}

pub(crate) fn sync_catalog_now<'a>(
    health: &'a ProviderHealth,
    config: &'a AppConfig,
    database: Option<&'a Database>,
) -> Pin<Box<dyn Future<Output = Result<(), ()>> + Send + 'a>> {
    Box::pin(async move {
        let (catalog, _) = catalog_snapshot(config, database, None, Vec::new()).await?;
        health.sync_catalog(catalog);
        Ok(())
    })
}

async fn catalog_snapshot(
    config: &AppConfig,
    database: Option<&Database>,
    ledger: Option<&LlmUsageLedger>,
    extra_active: Vec<String>,
) -> Result<(Vec<(ProviderRef, bool)>, HashSet<String>), ()> {
    let mut catalog = Vec::new();
    let mut active = extra_active.into_iter().collect::<HashSet<_>>();
    if let Some(database) = database {
        let database_rows = database.provider_health_catalog().await.map_err(|_| ())?;
        for row in database_rows {
            let provider = ProviderRef {
                origin: ProviderOrigin::Database,
                kind: row.kind,
                key: row.key.clone(),
            };
            if row.bound {
                active.insert(row.key);
            }
            catalog.push((provider, row.enabled));
        }
    }
    for snapshot in crate::providers::config_catalog::deployment_snapshots(config) {
        let provider = ProviderRef::parse(
            &format!("config:{}:{}", snapshot.kind, snapshot.key),
            Some(&snapshot.kind),
        )
        .map_err(|_| ())?;
        if is_config_default(config, &snapshot.kind, &snapshot.key) {
            active.insert(provider.public_key());
        }
        catalog.push((provider, true));
    }
    if let Some(ledger) = ledger {
        let since = unix_seconds(SystemTime::now()).saturating_sub(
            i64::try_from(
                config
                    .provider_health
                    .usage_window()
                    .unwrap_or(Duration::from_secs(86_400))
                    .as_secs(),
            )
            .unwrap_or(i64::MAX),
        );
        active.extend(ledger.provider_keys_since(since).await.map_err(|_| ())?);
    }
    Ok((catalog, active))
}

fn is_config_default(config: &AppConfig, kind: &str, key: &str) -> bool {
    let configured = match kind {
        "llm" => {
            config.provider_defaults.llm == key
                || config.provider_defaults.vision.as_deref() == Some(key)
        }
        "vad" => config.provider_defaults.vad == key,
        "asr" => config.provider_defaults.asr == key,
        "tts" => config.provider_defaults.tts == key,
        _ => false,
    };
    configured && deployment_provider_snapshot(config, kind, key).is_ok()
}

fn entry_is_stale(
    entry: Option<&crate::services::provider::health::HealthEntry>,
    now: SystemTime,
    stale_after: Duration,
) -> bool {
    entry
        .and_then(|entry| entry.checked_at)
        .and_then(|checked| now.duration_since(checked).ok())
        .is_none_or(|age| age >= stale_after)
}

fn probe_eligible(
    enabled: bool,
    used: bool,
    traffic_changed: bool,
    viewers: usize,
    entry: Option<&crate::services::provider::health::HealthEntry>,
    now: SystemTime,
    stale_after: Duration,
) -> bool {
    enabled
        && !traffic_changed
        && (used || (viewers > 0 && entry_is_stale(entry, now, stale_after)))
}

fn probe_interval(
    entry: Option<&crate::services::provider::health::HealthEntry>,
    used_interval: Duration,
) -> Duration {
    entry.map_or(used_interval, |entry| {
        if entry.status == HealthStatus::Down {
            let index = usize::from(entry.consecutive_failures.saturating_sub(2))
                .min(DOWN_BACKOFF.len() - 1);
            DOWN_BACKOFF[index]
        } else {
            used_interval
        }
    })
}

fn jitter(base: Duration, provider: &ProviderRef, now: SystemTime) -> Duration {
    let epoch_bucket = unix_seconds(now).div_euclid(30);
    let key_hash = provider.public_key().bytes().fold(0_u64, |hash, byte| {
        hash.wrapping_mul(33).wrapping_add(u64::from(byte))
    });
    let sample = key_hash.wrapping_add(epoch_bucket as u64) % 401;
    let signed_permille = i64::try_from(sample).unwrap_or(0) - 200;
    let millis = i128::try_from(base.as_millis()).unwrap_or(i128::MAX);
    let jittered = (millis + millis.saturating_mul(i128::from(signed_permille)) / 1000).max(1);
    Duration::from_millis(u64::try_from(jittered).unwrap_or(u64::MAX))
}

fn unix_seconds(now: SystemTime) -> i64 {
    now.duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        providers::config_catalog::ProviderOrigin,
        services::provider::health::{HealthEntry, HealthReason},
    };

    fn entry(
        source: HealthSource,
        status: HealthStatus,
        failures: u8,
        checked_at: SystemTime,
    ) -> HealthEntry {
        HealthEntry {
            provider: ProviderRef {
                origin: ProviderOrigin::Config,
                kind: "llm".into(),
                key: "primary".into(),
            },
            status,
            reason: HealthReason::Ok,
            checked_at: Some(checked_at),
            latency_ms: None,
            consecutive_failures: failures,
            source,
            detail: None,
        }
    }

    #[test]
    fn provider_health_active_schedule_uses_five_minute_interval_with_twenty_percent_jitter() {
        let provider = ProviderRef {
            origin: ProviderOrigin::Config,
            kind: "llm".into(),
            key: "primary".into(),
        };
        let interval = jitter(
            Duration::from_secs(300),
            &provider,
            UNIX_EPOCH + Duration::from_secs(900),
        );
        assert!((240..=360).contains(&interval.as_secs()));
    }

    #[test]
    fn provider_health_unused_probes_are_lazy_viewer_gated_and_stale_only() {
        let now = UNIX_EPOCH + Duration::from_secs(10_000);
        let stale = entry(
            HealthSource::Probe,
            HealthStatus::Unknown,
            0,
            now - Duration::from_secs(900),
        );
        let fresh = entry(
            HealthSource::Probe,
            HealthStatus::Up,
            0,
            now - Duration::from_secs(10),
        );
        assert!(!probe_eligible(
            true,
            false,
            false,
            0,
            Some(&stale),
            now,
            Duration::from_secs(900)
        ));
        assert!(probe_eligible(
            true,
            false,
            false,
            1,
            Some(&stale),
            now,
            Duration::from_secs(900)
        ));
        assert!(!probe_eligible(
            true,
            false,
            false,
            1,
            Some(&fresh),
            now,
            Duration::from_secs(900)
        ));
    }

    #[test]
    fn provider_health_disabled_and_recent_traffic_are_never_probe_candidates() {
        let now = UNIX_EPOCH + Duration::from_secs(10_000);
        let stale = entry(
            HealthSource::Traffic,
            HealthStatus::Up,
            0,
            now - Duration::from_secs(900),
        );
        assert!(!probe_eligible(
            false,
            true,
            false,
            1,
            Some(&stale),
            now,
            Duration::from_secs(60)
        ));
        assert!(!probe_eligible(
            true,
            true,
            true,
            1,
            Some(&stale),
            now,
            Duration::from_secs(60)
        ));
        assert!(probe_eligible(
            true,
            true,
            false,
            0,
            Some(&stale),
            now,
            Duration::from_secs(60)
        ));
    }

    #[test]
    fn provider_health_down_backoff_grows_and_caps_at_five_minutes() {
        let now = SystemTime::now();
        let first = entry(HealthSource::Probe, HealthStatus::Down, 2, now);
        let capped = entry(HealthSource::Probe, HealthStatus::Down, 8, now);
        assert_eq!(
            probe_interval(Some(&first), Duration::from_secs(300)),
            Duration::from_secs(60)
        );
        assert_eq!(
            probe_interval(Some(&capped), Duration::from_secs(300)),
            Duration::from_secs(300)
        );
    }

    #[test]
    fn provider_health_probe_semaphore_bounds_parallel_work_at_four() {
        let semaphore = tokio::sync::Semaphore::new(MAX_CONCURRENT_PROBES);
        let permits = (0..MAX_CONCURRENT_PROBES)
            .map(|_| semaphore.try_acquire().unwrap())
            .collect::<Vec<_>>();
        assert!(semaphore.try_acquire().is_err());
        drop(permits);
        assert!(semaphore.try_acquire().is_ok());
    }
}
