use std::{
    collections::HashMap,
    fmt,
    sync::{
        Arc, OnceLock, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use tokio::{
    sync::{Mutex, OwnedSemaphorePermit, Semaphore},
    time::Instant,
};

use super::policy::{host_is_allowed, url_host, validate_session_request};
use super::{
    Browser, BrowserAvailability, BrowserCookie, BrowserError, BrowserPageStatus, BrowserRole,
    BrowserSession, PageLoad, SessionRequest, WaitUntil,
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

    pub fn from_browser_config(config: &crate::BrowserConfig) -> Result<Self, String> {
        config.validate()?;
        let mut runtime = Self::new(
            config.max_sessions,
            Duration::from_secs(config.acquire_timeout_secs),
        );
        for (role, endpoint) in [
            (BrowserRole::Crawl, &config.crawl),
            (BrowserRole::Trusted, &config.trusted),
            (BrowserRole::SiteAuth, &config.site_auth),
            (BrowserRole::News, &config.news),
        ] {
            if let Some(endpoint) = endpoint {
                runtime = runtime.with_adapter(
                    role,
                    Arc::new(
                        super::ConnectedBrowser::new(&endpoint.endpoint)
                            .map_err(|error| error.to_string())?,
                    ),
                );
            }
        }
        Ok(runtime)
    }
}

impl Default for BrowserRuntimeConfig {
    fn default() -> Self {
        Self::new(4, Duration::from_secs(10))
    }
}

pub(super) struct BrowserRuntime {
    adapters: HashMap<BrowserRole, Arc<dyn Browser>>,
    capacity: Arc<Semaphore>,
    acquire_timeout: Duration,
    stopped: AtomicBool,
    active_sessions: Mutex<HashMap<u64, Weak<RuntimeSession>>>,
    next_session_id: AtomicU64,
}

impl BrowserRuntime {
    pub(super) fn new(config: BrowserRuntimeConfig) -> Self {
        Self {
            adapters: config.adapters,
            capacity: Arc::new(Semaphore::new(config.max_sessions)),
            acquire_timeout: config.acquire_timeout,
            stopped: AtomicBool::new(false),
            active_sessions: Mutex::new(HashMap::new()),
            next_session_id: AtomicU64::new(1),
        }
    }

    pub(super) fn stop_acquisition(&self) {
        self.stopped.store(true, Ordering::Release);
        self.capacity.close();
    }

    pub(super) async fn shutdown_until(&self, deadline: Instant) {
        self.stop_acquisition();
        let sessions = {
            let mut active = self.active_sessions.lock().await;
            let sessions = active
                .values()
                .filter_map(Weak::upgrade)
                .collect::<Vec<_>>();
            active.clear();
            sessions
        };
        let close_all =
            futures_util::future::join_all(sessions.iter().map(|session| session.close()));
        let _ = tokio::time::timeout_at(deadline, close_all).await;
    }
}

#[async_trait::async_trait]
impl Browser for BrowserRuntime {
    fn availability(&self, role: BrowserRole) -> BrowserAvailability {
        if self.stopped.load(Ordering::Acquire) {
            return BrowserAvailability::Unavailable {
                reason: "browser runtime is shutting down".into(),
            };
        }
        match self.adapters.get(&role) {
            Some(adapter) => adapter.availability(role),
            None => BrowserAvailability::Unavailable {
                reason: format!("browser role {role:?} is not configured"),
            },
        }
    }

    async fn open_session(
        &self,
        mut request: SessionRequest,
    ) -> Result<Arc<dyn BrowserSession>, BrowserError> {
        if self.stopped.load(Ordering::Acquire) {
            return Err(BrowserError::Unavailable(
                "browser runtime is shutting down".into(),
            ));
        }
        validate_session_request(&mut request)?;

        let role = request.role;
        let allowed_hosts = request.allowed_hosts.clone();
        let adapter = self.adapters.get(&request.role).ok_or_else(|| {
            BrowserError::Unavailable(format!("browser role {:?} is not configured", request.role))
        })?;
        if let BrowserAvailability::Unavailable { reason } = adapter.availability(request.role) {
            return Err(BrowserError::Unavailable(reason));
        }

        let permit = tokio::time::timeout(
            self.acquire_timeout,
            Arc::clone(&self.capacity).acquire_owned(),
        )
        .await
        .map_err(|_| BrowserError::Busy)?
        .map_err(|_| BrowserError::Unavailable("browser runtime is shutting down".into()))?;

        let session = adapter.open_session(request).await?;
        let session = Arc::new(RuntimeSession {
            inner: session,
            role,
            allowed_hosts,
            permit: Mutex::new(Some(permit)),
        });
        let id = self.next_session_id.fetch_add(1, Ordering::Relaxed);
        let mut active = self.active_sessions.lock().await;
        active.retain(|_, session| session.strong_count() > 0);
        if self.stopped.load(Ordering::Acquire) {
            drop(active);
            session.close().await;
            return Err(BrowserError::Unavailable(
                "browser runtime is shutting down".into(),
            ));
        }
        active.insert(id, Arc::downgrade(&session));
        drop(active);
        Ok(session)
    }
}

struct RuntimeSession {
    inner: Arc<dyn BrowserSession>,
    role: BrowserRole,
    allowed_hosts: Vec<String>,
    permit: Mutex<Option<OwnedSemaphorePermit>>,
}

impl RuntimeSession {
    fn check_site_auth_url(&self, value: &str) -> Result<(), BrowserError> {
        if self.role != BrowserRole::SiteAuth {
            return Ok(());
        }
        let host = url_host(value).unwrap_or_else(|| "invalid URL".into());
        if host_is_allowed(&host, &self.allowed_hosts) {
            Ok(())
        } else {
            Err(BrowserError::HostNotAllowed(host))
        }
    }

    async fn close_on_host_violation<T>(
        &self,
        result: Result<T, BrowserError>,
    ) -> Result<T, BrowserError> {
        if matches!(&result, Err(BrowserError::HostNotAllowed(_))) {
            self.close().await;
        }
        result
    }
}

#[async_trait::async_trait]
impl BrowserSession for RuntimeSession {
    async fn navigate(
        &self,
        url: &str,
        wait: WaitUntil,
        timeout: Duration,
    ) -> Result<PageLoad, BrowserError> {
        if let Err(error) = self.check_site_auth_url(url) {
            self.close().await;
            return Err(error);
        }
        let result = self.inner.navigate(url, wait, timeout).await;
        let result = self.close_on_host_violation(result).await?;
        if let Err(error) = self.check_site_auth_url(&result.final_url) {
            self.close().await;
            return Err(error);
        }
        Ok(result)
    }

    async fn evaluate_json(
        &self,
        expression: &str,
        await_promise: bool,
        timeout: Duration,
    ) -> Result<serde_json::Value, BrowserError> {
        let result = self
            .inner
            .evaluate_json(expression, await_promise, timeout)
            .await;
        self.close_on_host_violation(result).await
    }

    async fn call_function(
        &self,
        function_declaration: &str,
        args: Vec<serde_json::Value>,
        timeout: Duration,
    ) -> Result<serde_json::Value, BrowserError> {
        let result = self
            .inner
            .call_function(function_declaration, args, timeout)
            .await;
        self.close_on_host_violation(result).await
    }

    async fn cookies(&self, urls: &[&str]) -> Result<Vec<BrowserCookie>, BrowserError> {
        let result = self.inner.cookies(urls).await;
        self.close_on_host_violation(result).await
    }

    async fn page_markdown(
        &self,
        selector: Option<&str>,
        max_bytes: u32,
    ) -> Result<Option<String>, BrowserError> {
        let result = self.inner.page_markdown(selector, max_bytes).await;
        self.close_on_host_violation(result).await
    }

    async fn page_status(&self) -> Result<BrowserPageStatus, BrowserError> {
        let result = self.inner.page_status().await;
        self.close_on_host_violation(result).await
    }

    async fn limit_loading(&self) -> Result<(), BrowserError> {
        let result = self.inner.limit_loading().await;
        self.close_on_host_violation(result).await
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
    runtime: OnceLock<Arc<BrowserRuntime>>,
    unavailable: OnceLock<Arc<BrowserRuntime>>,
}

impl BrowserRuntimeRegistry {
    pub(super) fn init(&self, config: BrowserRuntimeConfig) -> bool {
        self.runtime
            .set(Arc::new(BrowserRuntime::new(config)))
            .is_ok()
    }

    pub(super) fn init_with_control(&self, config: BrowserRuntimeConfig) -> BrowserRuntimeControl {
        let _ = self.runtime.set(Arc::new(BrowserRuntime::new(config)));
        BrowserRuntimeControl(Arc::clone(
            self.runtime.get().expect("runtime was installed"),
        ))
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

#[derive(Clone)]
pub struct BrowserRuntimeControl(Arc<BrowserRuntime>);

impl BrowserRuntimeControl {
    pub fn stop_acquisition(&self) {
        self.0.stop_acquisition();
    }

    pub async fn shutdown_until(&self, deadline: Instant) {
        self.0.shutdown_until(deadline).await;
    }
}

impl fmt::Debug for BrowserRuntimeControl {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("BrowserRuntimeControl")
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

pub(super) fn init_with_control(config: BrowserRuntimeConfig) -> BrowserRuntimeControl {
    global_registry().init_with_control(config)
}

#[cfg(any(test, feature = "test-support"))]
pub(super) fn local_runtime(
    config: BrowserRuntimeConfig,
) -> (Arc<dyn Browser>, BrowserRuntimeControl) {
    let runtime = Arc::new(BrowserRuntime::new(config));
    (
        Arc::clone(&runtime) as Arc<dyn Browser>,
        BrowserRuntimeControl(runtime),
    )
}

pub(super) fn shared() -> Arc<dyn Browser> {
    global_registry().shared()
}
