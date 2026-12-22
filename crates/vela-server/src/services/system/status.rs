//! Shared safe system summary for Admin and System MCP.
use crate::{
    config::EffectiveProviderBindings,
    database::Database,
    lifecycle::{Readiness, RuntimeLifecycle},
    providers::{DatabaseRuntimeSnapshot, RuntimeCatalog},
    services::provider_runtime::ProviderRuntimeManager,
    session::SessionMetrics,
};
use std::{sync::Arc, time::Instant};

pub(crate) struct SystemStatus {
    pub database: Option<Arc<Database>>,
    pub started_at: Instant,
    pub lifecycle: Arc<RuntimeLifecycle>,
    pub provider_runtime_manager: Option<Arc<ProviderRuntimeManager>>,
    pub session_metrics: Arc<SessionMetrics>,
    pub database_runtime_snapshot: Option<Arc<DatabaseRuntimeSnapshot>>,
    pub runtimes: Arc<RuntimeCatalog>,
    pub required_providers: EffectiveProviderBindings,
    pub startup_complete: bool,
}

impl SystemStatus {
    pub async fn readiness(&self) -> Readiness {
        self.readiness_with_database_reachability(None).await
    }

    async fn readiness_with_database_reachability(
        &self,
        database_reachable: Option<bool>,
    ) -> Readiness {
        if !self.lifecycle.gate().is_open() {
            return Readiness::ShuttingDown;
        }
        if self.database.is_none() {
            // The database is configured but this process never opened one, so nothing about the
            // schema is authoritative.  Startup refused to bind in that case; reaching here means
            // a test or an embedder constructed the state directly, and it is still not ready.
            return Readiness::StartupIncomplete;
        }
        if !self.startup_complete {
            return Readiness::StartupIncomplete;
        }
        if self.required_runtime_missing() {
            return Readiness::RequiredRuntimeUnavailable;
        }
        match database_reachable {
            Some(false) => return Readiness::DatabaseUnreachable,
            Some(true) => {}
            None => {
                if let Some(database) = &self.database
                    && database.is_reachable().await.is_err()
                {
                    return Readiness::DatabaseUnreachable;
                }
            }
        }
        Readiness::Ready
    }

    /// Whether an injected test provider the fallback defaults name is missing.
    ///
    /// This is a map lookup against the already-loaded RuntimeCatalog.  It prepares nothing, opens
    /// no model and resolves no secret — a required provider that could not be materialized never
    /// reached the listener in the first place, so this only catches state assembled some other
    /// way.
    fn required_runtime_missing(&self) -> bool {
        let providers = &self.required_providers;
        if [
            &providers.vad,
            &providers.asr,
            &providers.llm,
            &providers.tts,
        ]
        .iter()
        .all(|key| key.is_empty())
        {
            // A deployment keeps its defaults in the database; they load per session.
            return false;
        }
        self.runtimes.resolve(providers).is_err()
    }

    /// Session metrics are published inside the provider runtime's, where dashboards read them.
    fn provider_runtime(&self) -> Option<serde_json::Value> {
        let manager = self.provider_runtime_manager.as_ref()?;
        let mut metrics = manager.metrics().snapshot();
        merge(&mut metrics, self.session_metrics.snapshot());
        Some(serde_json::json!({"accounting": manager.accounting(), "metrics": metrics}))
    }

    pub async fn summary(&self) -> Result<serde_json::Value, sqlx::Error> {
        let database = self.database.as_ref().ok_or(sqlx::Error::PoolClosed)?;
        let database_reachable = database.is_reachable().await.is_ok();
        let database_status = if database_reachable {
            "ready"
        } else {
            "unavailable"
        };
        if database_status == "unavailable" {
            return Ok(
                serde_json::json!({"status":self.readiness_with_database_reachability(Some(false)).await.as_str(),"version":env!("CARGO_PKG_VERSION"),"uptime_seconds":self.started_at.elapsed().as_secs(),"database":{"enabled":true,"status":"unavailable"},"providers":{"configured":null,"loaded":null,"stale":null,"failed":null},"sessions":{"active":self.lifecycle.drain().active()},"provider_runtime":self.provider_runtime()}),
            );
        }
        let tracked = self
            .provider_runtime_manager
            .as_ref()
            .map(|manager| manager.tracked_database_ids());
        let (configured, rows) = match database.provider_overview(tracked).await {
            Ok(value) => value,
            Err(cause) => return Err(cause),
        };
        let (mut loaded, mut stale, mut failed) = (0_u64, 0_u64, 0_u64);
        for (provider_id, key, revision) in &rows {
            if let Some(manager) = &self.provider_runtime_manager {
                match manager.inspect(*provider_id, *revision).desired_state {
                    crate::services::provider_runtime::RuntimeState::Ready => loaded += 1,
                    crate::services::provider_runtime::RuntimeState::Failed
                    | crate::services::provider_runtime::RuntimeState::Quarantined => failed += 1,
                    _ => stale += 1,
                }
                continue;
            }
            match self
                .database_runtime_snapshot
                .as_deref()
                .map(|snapshot| snapshot.runtime_state(key, *revision).status)
            {
                Some(crate::providers::DatabaseRuntimeStatus::Loaded) => loaded += 1,
                Some(crate::providers::DatabaseRuntimeStatus::Unavailable) => failed += 1,
                Some(crate::providers::DatabaseRuntimeStatus::NotLoaded) | None => stale += 1,
            }
        }
        if self.provider_runtime_manager.is_some() {
            stale = (configured as u64).saturating_sub(loaded + failed);
        }
        Ok(
            serde_json::json!({"status":self.readiness_with_database_reachability(Some(true)).await.as_str(),"version":env!("CARGO_PKG_VERSION"),"uptime_seconds":self.started_at.elapsed().as_secs(),"database":{"enabled":true,"status":database_status},"providers":{"configured":configured,"loaded":loaded,"stale":stale,"failed":failed},"sessions":{"active":self.lifecycle.drain().active()},"provider_runtime":self.provider_runtime()}),
        )
    }
}

/// Adds `from` to `into`, descending into objects both have.
fn merge(into: &mut serde_json::Value, from: serde_json::Value) {
    match (into, from) {
        (serde_json::Value::Object(into), serde_json::Value::Object(from)) => {
            for (key, value) in from {
                merge(into.entry(key).or_insert(serde_json::Value::Null), value);
            }
        }
        (into, from) => *into = from,
    }
}
