use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use serde_json::{Value, json};
use tokio::sync::{Mutex, mpsc};

use super::{
    BrowserCapabilities, BrowserCookie, BrowserError, BrowserSession, CdpConnection, CdpError,
    CdpEvent, CdpEventReceiver, CookieParam, PageLoad, ResourceKind, SameSite, SessionRequest,
    WaitUntil,
};
use crate::config::SecretString;

const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);
const COOKIE_TIMEOUT: Duration = Duration::from_secs(5);
const FETCH_TIMEOUT: Duration = Duration::from_secs(5);
const NAVIGATION_EVENT_CAPACITY: usize = 256;

static RESOURCE_BLOCKING_UNAVAILABLE_LOGGED: AtomicBool = AtomicBool::new(false);

pub(in crate::browser) struct CdpBrowserSession {
    connection: Arc<CdpConnection>,
    browser_context_id: String,
    session_id: String,
    events: Mutex<mpsc::Receiver<CdpEvent>>,
    event_task: tokio::task::JoinHandle<()>,
    closed: AtomicBool,
}

impl CdpBrowserSession {
    pub async fn open(
        connection: Arc<CdpConnection>,
        request: &SessionRequest,
    ) -> Result<Arc<Self>, BrowserError> {
        Self::open_with_capabilities(connection, request, BrowserCapabilities::default()).await
    }

    pub async fn open_with_capabilities(
        connection: Arc<CdpConnection>,
        request: &SessionRequest,
        capabilities: BrowserCapabilities,
    ) -> Result<Arc<Self>, BrowserError> {
        let _ = (request.role, &request.allowed_hosts);
        let context = connection
            .send(
                "Target.createBrowserContext",
                json!({ "disposeOnDetach": true }),
                OPEN_TIMEOUT,
            )
            .await
            .map_err(browser_error)?;
        let browser_context_id = context
            .get("browserContextId")
            .and_then(Value::as_str)
            .ok_or_else(|| BrowserError::Protocol("missing browserContextId".into()))?
            .to_string();

        let session = Self::open_in_context(
            Arc::clone(&connection),
            browser_context_id.clone(),
            &request.cookies,
            &request.block_resources,
            capabilities,
        )
        .await;
        match session {
            Ok(session) => Ok(session),
            Err(error) => {
                let _ = connection
                    .send(
                        "Target.disposeBrowserContext",
                        json!({ "browserContextId": browser_context_id }),
                        CLOSE_TIMEOUT,
                    )
                    .await;
                Err(error)
            }
        }
    }

    async fn open_in_context(
        connection: Arc<CdpConnection>,
        browser_context_id: String,
        cookies: &[CookieParam],
        block_resources: &[ResourceKind],
        capabilities: BrowserCapabilities,
    ) -> Result<Arc<Self>, BrowserError> {
        let target = connection
            .send(
                "Target.createTarget",
                json!({
                    "url": "about:blank",
                    "browserContextId": browser_context_id,
                }),
                OPEN_TIMEOUT,
            )
            .await
            .map_err(browser_error)?;
        let target_id = target
            .get("targetId")
            .and_then(Value::as_str)
            .ok_or_else(|| BrowserError::Protocol("missing targetId".into()))?;
        let attached = connection
            .send(
                "Target.attachToTarget",
                json!({ "targetId": target_id, "flatten": true }),
                OPEN_TIMEOUT,
            )
            .await
            .map_err(browser_error)?;
        let session_id = attached
            .get("sessionId")
            .and_then(Value::as_str)
            .ok_or_else(|| BrowserError::Protocol("missing CDP sessionId".into()))?
            .to_string();
        let events = connection.subscribe_events(&session_id);

        for domain in ["Page.enable", "Runtime.enable", "Network.enable"] {
            connection
                .send_in_session(Some(&session_id), domain, json!({}), OPEN_TIMEOUT)
                .await
                .map_err(browser_error)?;
        }
        if capabilities.lifecycle_events {
            connection
                .send_in_session(
                    Some(&session_id),
                    "Page.setLifecycleEventsEnabled",
                    json!({ "enabled": true }),
                    OPEN_TIMEOUT,
                )
                .await
                .map_err(browser_error)?;
        }
        let fetch_enabled = enable_resource_blocking(
            &connection,
            &session_id,
            capabilities.fetch,
            block_resources,
        )
        .await;
        for cookie in cookies {
            let result = connection
                .send_in_session(
                    Some(&session_id),
                    "Network.setCookie",
                    cookie_params(cookie),
                    COOKIE_TIMEOUT,
                )
                .await
                .map_err(browser_error)?;
            if result.get("success").and_then(Value::as_bool) == Some(false) {
                return Err(BrowserError::Protocol("browser rejected a cookie".into()));
            }
        }

        let (event_tx, event_rx) = mpsc::channel(NAVIGATION_EVENT_CAPACITY);
        let event_connection = Arc::clone(&connection);
        let event_session_id = session_id.clone();
        let event_task = tokio::spawn(async move {
            dispatch_events(
                events,
                event_tx,
                event_connection,
                event_session_id,
                fetch_enabled,
            )
            .await;
        });

        Ok(Arc::new(Self {
            connection,
            browser_context_id,
            session_id,
            events: Mutex::new(event_rx),
            event_task,
            closed: AtomicBool::new(false),
        }))
    }

    async fn wait_for_navigation(
        &self,
        frame_id: &str,
        loader_id: Option<&str>,
        wait: WaitUntil,
        deadline: tokio::time::Instant,
    ) -> Result<Option<u16>, BrowserError> {
        let mut committed = false;
        let mut same_document = false;
        let mut dom_content_loaded = false;
        let mut load = false;
        let mut http_status = None;
        let mut events = self.events.lock().await;

        loop {
            let event = tokio::time::timeout_at(deadline, events.recv())
                .await
                .map_err(|_| BrowserError::Timeout)?
                .ok_or(BrowserError::Crashed)?;

            if event.method == "Network.responseReceived"
                && event.params.get("type").and_then(Value::as_str) == Some("Document")
                && loader_id.is_some_and(|loader| {
                    event.params.get("loaderId").and_then(Value::as_str) == Some(loader)
                })
            {
                http_status = event
                    .params
                    .get("response")
                    .and_then(|response| response.get("status"))
                    .and_then(Value::as_u64)
                    .and_then(|status| u16::try_from(status).ok());
            }

            if event.method == "Page.frameNavigated"
                && let Some(frame) = event.params.get("frame")
                && frame.get("id").and_then(Value::as_str) == Some(frame_id)
                && frame.get("parentId").is_none()
                && loader_id.is_some_and(|loader| {
                    frame.get("loaderId").and_then(Value::as_str) == Some(loader)
                })
            {
                committed = true;
            }
            if event.method == "Page.navigatedWithinDocument"
                && event.params.get("frameId").and_then(Value::as_str) == Some(frame_id)
            {
                committed = true;
                same_document = true;
            }

            if event.method == "Page.lifecycleEvent"
                && event.params.get("frameId").and_then(Value::as_str) == Some(frame_id)
                && loader_id.is_some_and(|loader| {
                    event.params.get("loaderId").and_then(Value::as_str) == Some(loader)
                })
            {
                match event.params.get("name").and_then(Value::as_str) {
                    Some("DOMContentLoaded") => dom_content_loaded = true,
                    Some("load") => load = true,
                    _ => {}
                }
            }
            if committed && event.method == "Page.domContentEventFired" {
                dom_content_loaded = true;
            }
            if committed && event.method == "Page.loadEventFired" {
                load = true;
            }

            let reached = match wait {
                WaitUntil::Committed => committed,
                WaitUntil::DomContentLoaded => dom_content_loaded,
                WaitUntil::Load => load,
            };
            if same_document || reached {
                return Ok(http_status);
            }
        }
    }

    async fn evaluate(
        &self,
        expression: &str,
        await_promise: bool,
        timeout: Duration,
    ) -> Result<Value, BrowserError> {
        let result = self
            .connection
            .send_in_session(
                Some(&self.session_id),
                "Runtime.evaluate",
                json!({
                    "expression": expression,
                    "returnByValue": true,
                    "awaitPromise": await_promise,
                }),
                timeout,
            )
            .await
            .map_err(browser_error)?;
        if result.get("exceptionDetails").is_some() {
            return Err(BrowserError::JsException(
                "JavaScript execution failed".into(),
            ));
        }
        Ok(result
            .get("result")
            .and_then(|remote| remote.get("value"))
            .cloned()
            .unwrap_or(Value::Null))
    }

    async fn dispose_context(&self) {
        let _ = self
            .connection
            .send(
                "Target.disposeBrowserContext",
                json!({ "browserContextId": self.browser_context_id }),
                CLOSE_TIMEOUT,
            )
            .await;
    }
}

#[async_trait::async_trait]
impl BrowserSession for CdpBrowserSession {
    async fn navigate(
        &self,
        url: &str,
        wait: WaitUntil,
        timeout: Duration,
    ) -> Result<PageLoad, BrowserError> {
        let deadline = tokio::time::Instant::now() + timeout;
        let navigation = self
            .connection
            .send_in_session(
                Some(&self.session_id),
                "Page.navigate",
                json!({ "url": url }),
                timeout,
            )
            .await
            .map_err(browser_error)?;
        if navigation.get("errorText").is_some() {
            return Err(BrowserError::Protocol("Page.navigate failed".into()));
        }
        let frame_id = navigation
            .get("frameId")
            .and_then(Value::as_str)
            .ok_or_else(|| BrowserError::Protocol("Page.navigate omitted frameId".into()))?
            .to_owned();
        let loader_id = navigation.get("loaderId").and_then(Value::as_str);
        let http_status = self
            .wait_for_navigation(&frame_id, loader_id, wait, deadline)
            .await?;
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err(BrowserError::Timeout);
        }
        let final_url = self
            .evaluate("location.href", false, remaining)
            .await?
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| BrowserError::Protocol("location.href was not a string".into()))?;
        Ok(PageLoad {
            http_status,
            final_url,
        })
    }

    async fn evaluate_json(
        &self,
        expression: &str,
        await_promise: bool,
        timeout: Duration,
    ) -> Result<Value, BrowserError> {
        self.evaluate(expression, await_promise, timeout).await
    }

    async fn call_function(
        &self,
        function_declaration: &str,
        args: Vec<Value>,
        timeout: Duration,
    ) -> Result<Value, BrowserError> {
        let arguments: Vec<_> = args
            .into_iter()
            .map(|value| json!({"value": value}))
            .collect();
        let result = self
            .connection
            .send_in_session(
                Some(&self.session_id),
                "Runtime.callFunctionOn",
                json!({
                    "functionDeclaration": function_declaration,
                    "arguments": arguments,
                    "awaitPromise": true,
                    "returnByValue": true,
                }),
                timeout,
            )
            .await
            .map_err(browser_error)?;
        if result.get("exceptionDetails").is_some() {
            return Err(BrowserError::JsException(
                "JavaScript execution failed".into(),
            ));
        }
        Ok(result
            .get("result")
            .and_then(|remote| remote.get("value"))
            .cloned()
            .unwrap_or(Value::Null))
    }

    async fn cookies(&self, urls: &[&str]) -> Result<Vec<BrowserCookie>, BrowserError> {
        let result = self
            .connection
            .send_in_session(
                Some(&self.session_id),
                "Network.getCookies",
                json!({ "urls": urls }),
                COOKIE_TIMEOUT,
            )
            .await
            .map_err(browser_error)?;
        Ok(result
            .get("cookies")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(parse_cookie)
            .collect())
    }

    async fn close(&self) {
        if !self.closed.swap(true, Ordering::AcqRel) {
            self.event_task.abort();
            self.dispose_context().await;
        }
    }
}

impl Drop for CdpBrowserSession {
    fn drop(&mut self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        self.event_task.abort();
        let connection = Arc::clone(&self.connection);
        let browser_context_id = self.browser_context_id.clone();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                let _ = connection
                    .send(
                        "Target.disposeBrowserContext",
                        json!({ "browserContextId": browser_context_id }),
                        CLOSE_TIMEOUT,
                    )
                    .await;
            });
        }
    }
}

async fn enable_resource_blocking(
    connection: &CdpConnection,
    session_id: &str,
    fetch_available: bool,
    block_resources: &[ResourceKind],
) -> bool {
    if block_resources.is_empty() {
        return false;
    }
    if !fetch_available {
        warn_resource_blocking_unavailable();
        return false;
    }

    let patterns = block_resources
        .iter()
        .map(|resource| {
            let resource_type = match resource {
                ResourceKind::Image => "Image",
                ResourceKind::Media => "Media",
                ResourceKind::Font => "Font",
            };
            json!({
                "urlPattern": "*",
                "resourceType": resource_type,
                "requestStage": "Request"
            })
        })
        .collect::<Vec<_>>();
    if connection
        .send_in_session(
            Some(session_id),
            "Fetch.enable",
            json!({ "patterns": patterns }),
            OPEN_TIMEOUT,
        )
        .await
        .is_err()
    {
        warn_resource_blocking_unavailable();
        return false;
    }
    true
}

async fn dispatch_events(
    cdp_events: CdpEventReceiver,
    navigation_events: mpsc::Sender<CdpEvent>,
    connection: Arc<CdpConnection>,
    session_id: String,
    fetch_enabled: bool,
) {
    while let Some(event) = cdp_events.recv().await {
        if fetch_enabled && event.method == "Fetch.requestPaused" {
            if let Some(request_id) = event.params.get("requestId").and_then(Value::as_str) {
                let failed = connection
                    .send_in_session(
                        Some(&session_id),
                        "Fetch.failRequest",
                        json!({
                            "requestId": request_id,
                            "errorReason": "BlockedByClient"
                        }),
                        FETCH_TIMEOUT,
                    )
                    .await;
                if failed.is_err() {
                    let continued = connection
                        .send_in_session(
                            Some(&session_id),
                            "Fetch.continueRequest",
                            json!({ "requestId": request_id }),
                            FETCH_TIMEOUT,
                        )
                        .await;
                    warn_resource_blocking_unavailable();
                    if continued.is_err() {
                        tracing::debug!(
                            "browser endpoint could not release a paused request; closing the browser context will release it"
                        );
                    }
                }
            }
            continue;
        }
        if !is_navigation_event(&event) {
            continue;
        }
        if navigation_events.send(event).await.is_err() {
            break;
        }
    }
}

fn is_navigation_event(event: &CdpEvent) -> bool {
    match event.method.as_str() {
        "Page.frameNavigated"
        | "Page.navigatedWithinDocument"
        | "Page.lifecycleEvent"
        | "Page.domContentEventFired"
        | "Page.loadEventFired" => true,
        "Network.responseReceived" => {
            event.params.get("type").and_then(Value::as_str) == Some("Document")
        }
        _ => false,
    }
}

fn warn_resource_blocking_unavailable() {
    let _ = warn_resource_blocking_unavailable_once(&RESOURCE_BLOCKING_UNAVAILABLE_LOGGED);
}

fn warn_resource_blocking_unavailable_once(logged: &AtomicBool) -> bool {
    if !logged.swap(true, Ordering::Relaxed) {
        tracing::warn!(
            "browser endpoint does not support requested resource blocking; loading resources without blocking"
        );
        true
    } else {
        false
    }
}

fn cookie_params(cookie: &CookieParam) -> Value {
    json!({
        "name": cookie.name,
        "value": cookie.value,
        "domain": cookie.domain,
        "path": cookie.path,
        "secure": cookie.secure,
        "expires": cookie.expires,
    })
}

fn parse_cookie(value: &Value) -> Option<BrowserCookie> {
    let name = value.get("name")?.as_str()?.to_string();
    let cookie_value = value.get("value")?.as_str()?.to_string();
    let same_site = match value.get("sameSite").and_then(Value::as_str) {
        Some("Strict") => Some(SameSite::Strict),
        Some("Lax") => Some(SameSite::Lax),
        Some("None") => Some(SameSite::None),
        _ => None,
    };
    Some(BrowserCookie {
        name,
        value: SecretString::new(cookie_value),
        domain: value.get("domain")?.as_str()?.to_string(),
        path: value.get("path")?.as_str()?.to_string(),
        expires: value
            .get("expires")
            .and_then(Value::as_f64)
            .filter(|expires| *expires > 0.0)
            .map(|expires| expires as i64),
        secure: value
            .get("secure")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        http_only: value
            .get("httpOnly")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        same_site,
    })
}

fn browser_error(error: CdpError) -> BrowserError {
    match error {
        CdpError::Disconnected => BrowserError::Crashed,
        CdpError::Timeout => BrowserError::Timeout,
        CdpError::Protocol(message) => BrowserError::Protocol(message),
        CdpError::JsException => BrowserError::JsException("JavaScript execution failed".into()),
    }
}

#[cfg(test)]
mod tests;
