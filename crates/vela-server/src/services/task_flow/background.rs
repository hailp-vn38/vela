//! The background-task state the server holds, and the context its operations run in.
use crate::{
    config::AppConfig,
    database::{Database, secrets::SecretResolver},
    providers::RuntimeCatalog,
    services::provider_runtime::ProviderRuntimeManager,
};
use orchestrator::Orchestrator;
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
};

const MAX_IDEMPOTENCY_ENTRIES: usize = 256;

/// Mutable control-plane state for Admin Background settings and
/// idempotent job submission keys.
#[derive(Debug)]
pub(crate) struct BackgroundControl {
    pub background_settings: super::PersistedBackgroundSettings,
    pub background_revision: i64,
    /// Maps `Idempotency-Key` -> `(request_fingerprint, task_id)`.
    pub idempotency_ledger: HashMap<String, (String, String)>,
    pub idempotency_order: VecDeque<String>,
}

impl BackgroundControl {
    pub(crate) fn get_idempotent(&self, key: &str) -> Option<(String, String)> {
        self.idempotency_ledger.get(key).cloned()
    }

    pub(crate) fn insert_idempotent(&mut self, key: String, fingerprint: String, task_id: String) {
        if !self.idempotency_ledger.contains_key(&key) {
            while self.idempotency_order.len() >= MAX_IDEMPOTENCY_ENTRIES {
                if let Some(evicted) = self.idempotency_order.pop_front() {
                    self.idempotency_ledger.remove(&evicted);
                }
            }
            self.idempotency_order.push_back(key.clone());
        }
        self.idempotency_ledger.insert(key, (fingerprint, task_id));
    }
}

impl Default for BackgroundControl {
    fn default() -> Self {
        Self {
            background_settings: Default::default(),
            background_revision: 1,
            idempotency_ledger: HashMap::new(),
            idempotency_order: VecDeque::new(),
        }
    }
}

/// Background Tasks: the orchestrator and what configures it.
#[derive(Clone)]
pub struct BackgroundTasks {
    pub orchestrator: Option<Arc<Orchestrator>>,
    pub(crate) model_gateway: Option<Arc<super::model_gateway::ServerModelGateway>>,
    pub autoflow_notify: Option<Arc<tokio::sync::Notify>>,
    pub(crate) autoflow: Option<super::autoflow::AutoFlowHandle>,
    pub(crate) control: Arc<Mutex<BackgroundControl>>,
    pub(crate) skill_write_lock: Arc<tokio::sync::Mutex<()>>,
}

/// What background tasks need from the rest of the server to configure themselves.
pub struct TaskFlowContext {
    pub(crate) config: Arc<AppConfig>,
    pub(crate) database: Option<Arc<Database>>,
    pub(crate) secret_resolver: Arc<dyn SecretResolver>,
    pub(crate) runtimes: Arc<RuntimeCatalog>,
    pub(crate) runtime_manager: Option<Arc<ProviderRuntimeManager>>,
    pub(crate) background: BackgroundTasks,
}
