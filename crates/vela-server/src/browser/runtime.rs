use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
    time::Duration,
};

use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore};

use super::{
    Browser, BrowserAvailability, BrowserCookie, BrowserError, BrowserRole, BrowserSession,
    PageLoad, SessionRequest, WaitUntil,
};

pub struct BrowserRuntimeConfig {
    pub max_sessions: usize,
    pub acquire_timeout: Duration,
    adapters: HashMap<BrowserRole, Arc<dyn Browser>>,
}

impl BrowserRuntimeConfig {
    pub fn new(max_sessions: usize, acquire_timeout: Duration) -> Self {
        Self {
            max_sessions,
            acquire_timeout,
            adapters: HashMap::new(),
        }
    }

    pub fn with_adapter(mut self, role: BrowserRole, adapter: Arc<dyn Browser>) -> Self {
        self.adapters.insert(role, adapter);
        self
    }
}

impl Default for BrowserRuntimeConfig {
    fn default() -> Self {
        Self::new(4, Duration::from_secs(10))
    }
}

pub(super) struct BrowserRuntime {
    adapters: HashMap<BrowserRole, Arc<dyn Browser>>,
    sessions: Arc<Semaphore>,
    acquire_timeout: Duration,
}

impl BrowserRuntime {
    pub(super) fn new(config: BrowserRuntimeConfig) -> Self {
        Self {
            adapters: config.adapters,
            sessions: Arc::new(Semaphore::new(config.max_sessions)),
            acquire_timeout: config.acquire_timeout,
        }
    }
}

#[async_trait::async_trait]
impl Browser for BrowserRuntime {
    fn availability(&self, role: BrowserRole) -> BrowserAvailability {
        match self.adapters.get(&role) {
            Some(adapter) => adapter.availability(role),
            None => BrowserAvailability::Unavailable {
                reason: format!("browser role {role:?} is not configured"),
            },
        }
    }

    async fn open_session(
        &self,
        request: SessionRequest,
    ) -> Result<Arc<dyn BrowserSession>, BrowserError> {
        if request.role == BrowserRole::Crawl && !request.cookies.is_empty() {
            return Err(BrowserError::Protocol(
                "Crawl role cannot open a session with cookies".into(),
            ));
        }

        let adapter = self.adapters.get(&request.role).ok_or_else(|| {
            BrowserError::Unavailable(format!("browser role {:?} is not configured", request.role))
        })?;
        if let BrowserAvailability::Unavailable { reason } = adapter.availability(request.role) {
            return Err(BrowserError::Unavailable(reason));
        }

        let permit = tokio::time::timeout(
            self.acquire_timeout,
            Arc::clone(&self.sessions).acquire_owned(),
        )
        .await
        .map_err(|_| BrowserError::Busy)?
        .map_err(|_| BrowserError::Unavailable("browser runtime is shutting down".into()))?;

        let session = adapter.open_session(request).await?;
        Ok(Arc::new(RuntimeSession {
            inner: session,
            permit: Mutex::new(Some(permit)),
        }))
    }
}

struct RuntimeSession {
    inner: Arc<dyn BrowserSession>,
    permit: Mutex<Option<OwnedSemaphorePermit>>,
}

#[async_trait::async_trait]
impl BrowserSession for RuntimeSession {
    async fn navigate(
        &self,
        url: &str,
        wait: WaitUntil,
        timeout: Duration,
    ) -> Result<PageLoad, BrowserError> {
        self.inner.navigate(url, wait, timeout).await
    }

    async fn evaluate_json(
        &self,
        expression: &str,
        await_promise: bool,
        timeout: Duration,
    ) -> Result<serde_json::Value, BrowserError> {
        self.inner
            .evaluate_json(expression, await_promise, timeout)
            .await
    }

    async fn call_function(
        &self,
        function_declaration: &str,
        args: Vec<serde_json::Value>,
        timeout: Duration,
    ) -> Result<serde_json::Value, BrowserError> {
        self.inner
            .call_function(function_declaration, args, timeout)
            .await
    }

    async fn cookies(&self, urls: &[&str]) -> Result<Vec<BrowserCookie>, BrowserError> {
        self.inner.cookies(urls).await
    }

    async fn close(&self) {
        let mut permit = self.permit.lock().await;
        if permit.is_some() {
            self.inner.close().await;
            permit.take();
        }
    }
}

pub(super) struct BrowserRuntimeRegistry {
    runtime: OnceLock<Arc<dyn Browser>>,
    unavailable: OnceLock<Arc<dyn Browser>>,
}

impl BrowserRuntimeRegistry {
    pub(super) fn init(&self, config: BrowserRuntimeConfig) -> bool {
        self.runtime
            .set(Arc::new(BrowserRuntime::new(config)))
            .is_ok()
    }

    pub(super) fn shared(&self) -> Arc<dyn Browser> {
        self.runtime.get().cloned().unwrap_or_else(|| {
            Arc::clone(
                self.unavailable
                    .get_or_init(|| Arc::new(BrowserRuntime::new(BrowserRuntimeConfig::default()))),
            )
        })
    }
}

impl Default for BrowserRuntimeRegistry {
    fn default() -> Self {
        Self {
            runtime: OnceLock::new(),
            unavailable: OnceLock::new(),
        }
    }
}

fn global_registry() -> &'static BrowserRuntimeRegistry {
    static GLOBAL: OnceLock<BrowserRuntimeRegistry> = OnceLock::new();
    GLOBAL.get_or_init(BrowserRuntimeRegistry::default)
}

pub(super) fn init(config: BrowserRuntimeConfig) -> bool {
    global_registry().init(config)
}

pub(super) fn shared() -> Arc<dyn Browser> {
    global_registry().shared()
}
