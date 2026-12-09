use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use serde_json::{Value, json};
use tokio::sync::{Mutex, mpsc, watch};

use super::policy::{host_is_allowed, url_host, validate_session_request};
use super::{
    BrowserCapabilities, BrowserCookie, BrowserError, BrowserRole, BrowserSession, CdpConnection,
    CdpError, CdpEvent, CdpEventReceiver, CookieParam, PageLoad, ResourceKind, SameSite,
    SessionRequest, WaitUntil,
};
use crate::config::SecretString;

const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);
const COOKIE_TIMEOUT: Duration = Duration::from_secs(5);
const FETCH_TIMEOUT: Duration = Duration::from_secs(5);
const LP_TIMEOUT: Duration = Duration::from_secs(10);
const NAVIGATION_EVENT_CAPACITY: usize = 256;

static RESOURCE_BLOCKING_UNAVAILABLE_LOGGED: AtomicBool = AtomicBool::new(false);
static SITE_AUTH_BLOCKING_UNAVAILABLE_LOGGED: AtomicBool = AtomicBool::new(false);

pub(in crate::browser) struct CdpBrowserSession {
    connection: Arc<CdpConnection>,
    browser_context_id: String,
    session_id: String,
    events: Mutex<mpsc::Receiver<CdpEvent>>,
    event_task: tokio::task::JoinHandle<()>,
    closed: Arc<AtomicBool>,
    role: BrowserRole,
    allowed_hosts: Vec<String>,
    host_violation: watch::Receiver<Option<String>>,
    capabilities: BrowserCapabilities,
}

impl CdpBrowserSession {
    #[cfg(test)]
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
        let mut request = request.clone();
        validate_session_request(&mut request)?;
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
            request.role,
            &request.allowed_hosts,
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
        role: BrowserRole,
        allowed_hosts: &[String],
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
        // An engine that auto-attached the page announced the session before answering
        // createTarget. Attaching again would give the page two sessions, and such an engine may
        // deliver page-driven events (Fetch.requestPaused, frameNavigated) to either one.
        let session_id = match connection.take_auto_attached_session(target_id) {
            Some(session_id) => session_id,
            None => {
                let attached = connection
                    .send(
                        "Target.attachToTarget",
                        json!({ "targetId": target_id, "flatten": true }),
                        OPEN_TIMEOUT,
                    )
                    .await
                    .map_err(browser_error)?;
                // The engine may also announce this attach; drop that entry.
                let _ = connection.take_auto_attached_session(target_id);
                attached
                    .get("sessionId")
                    .and_then(Value::as_str)
                    .ok_or_else(|| BrowserError::Protocol("missing CDP sessionId".into()))?
                    .to_string()
            }
        };
        let events = connection.subscribe_events(&session_id);

        for domain in ["Page.enable", "Runtime.enable", "Network.enable"] {
            connection
                .send_in_session(Some(&session_id), domain, json!({}), OPEN_TIMEOUT)
                .await
                .map_err(browser_error)?;
        }
        if capabilities.lifecycle_events
            && connection
                .send_in_session(
                    Some(&session_id),
                    "Page.setLifecycleEventsEnabled",
                    json!({ "enabled": true }),
                    OPEN_TIMEOUT,
                )
                .await
                .is_err()
        {
            tracing::debug!("browser endpoint rejected Page.setLifecycleEventsEnabled");
        }
        let fetch_enabled = enable_request_interception(
            &connection,
            &session_id,
            capabilities.fetch,
            capabilities.fetch_continue_request,
            role,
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
        let event_context_id = browser_context_id.clone();
        let event_allowed_hosts = allowed_hosts.to_vec();
        let event_block_resources = block_resources.to_vec();
        let closed = Arc::new(AtomicBool::new(false));
        let event_closed = Arc::clone(&closed);
        let (event_host_violation, host_violation) = watch::channel(None);
        let event_task = tokio::spawn(async move {
            dispatch_events(
                events,
                event_tx,
                event_connection,
                event_session_id,
                event_context_id,
                fetch_enabled,
                role,
                event_allowed_hosts,
                event_block_resources,
                event_host_violation,
                event_closed,
            )
            .await;
        });

        Ok(Arc::new(Self {
            connection,
            browser_context_id,
            session_id,
            events: Mutex::new(event_rx),
            event_task,
            closed,
            role,
            allowed_hosts: allowed_hosts.to_vec(),
            host_violation,
            capabilities,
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
        let mut host_violation = self.host_violation.clone();

        loop {
            if let Some(host) = host_violation.borrow().clone() {
                return Err(BrowserError::HostNotAllowed(host));
            }
            let event = tokio::select! {
                result = tokio::time::timeout_at(deadline, events.recv()) => {
                    result.map_err(|_| BrowserError::Timeout)?.ok_or(BrowserError::Crashed)?
                }
                changed = host_violation.changed() => {
                    if changed.is_err() {
                        return Err(BrowserError::Crashed);
                    }
                    if let Some(host) = host_violation.borrow().clone() {
                        return Err(BrowserError::HostNotAllowed(host));
                    }
                    continue;
                }
            };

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
            // `Page.navigate` omits `loaderId` only for a same-document navigation; otherwise
            // this event is a page-driven pushState/hash change, not the requested navigation.
            if loader_id.is_none()
                && event.method == "Page.navigatedWithinDocument"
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

    fn host_violation(&self) -> Option<String> {
        self.host_violation.borrow().clone()
    }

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

    async fn ensure_allowed(&self) -> Result<(), BrowserError> {
        if let Some(host) = self.host_violation() {
            self.close().await;
            return Err(BrowserError::HostNotAllowed(host));
        }
        Ok(())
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

    async fn navigate_inner(
        &self,
        url: &str,
        wait: WaitUntil,
        timeout: Duration,
    ) -> Result<PageLoad, BrowserError> {
        let deadline = tokio::time::Instant::now() + timeout;
        {
            // Events buffered since the previous navigation belong to the old document.
            let mut events = self.events.lock().await;
            while events.try_recv().is_ok() {}
        }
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
        self.check_site_auth_url(&final_url)?;
        Ok(PageLoad {
            http_status,
            final_url,
        })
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
        self.ensure_allowed().await?;
        if let Err(error) = self.check_site_auth_url(url) {
            self.close().await;
            return Err(error);
        }
        let result = self.navigate_inner(url, wait, timeout).await;
        self.close_on_host_violation(result).await
    }

    async fn evaluate_json(
        &self,
        expression: &str,
        await_promise: bool,
        timeout: Duration,
    ) -> Result<Value, BrowserError> {
        self.ensure_allowed().await?;
        let result = self.evaluate(expression, await_promise, timeout).await;
        self.close_on_host_violation(result).await
    }

    async fn call_function(
        &self,
        function_declaration: &str,
        args: Vec<Value>,
        timeout: Duration,
    ) -> Result<Value, BrowserError> {
        self.ensure_allowed().await?;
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
            .map_err(call_function_error);
        let result = self.close_on_host_violation(result).await?;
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
        self.ensure_allowed().await?;
        let result = self
            .connection
            .send_in_session(
                Some(&self.session_id),
                "Network.getCookies",
                json!({ "urls": urls }),
                COOKIE_TIMEOUT,
            )
            .await
            .map_err(browser_error);
        let result = self.close_on_host_violation(result).await?;
        Ok(result
            .get("cookies")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(parse_cookie)
            .collect())
    }

    async fn page_markdown(
        &self,
        selector: Option<&str>,
        max_bytes: u32,
    ) -> Result<Option<String>, BrowserError> {
        self.ensure_lp_supported()?;
        self.ensure_allowed().await?;
        let (method, params) = match selector {
            Some(selector) => (
                "LP.dump",
                json!({
                    "format": "markdown",
                    "selector": selector,
                    "maxBytes": max_bytes,
                }),
            ),
            None => ("LP.getMarkdown", json!({})),
        };
        let result = self
            .connection
            .send_in_session(Some(&self.session_id), method, params, LP_TIMEOUT)
            .await;
        let result = match result {
            Ok(result) => result,
            Err(CdpError::InvalidParams) if selector.is_some() => return Ok(None),
            Err(error) => return Err(browser_error(error)),
        };
        let field = if selector.is_some() {
            "content"
        } else {
            "markdown"
        };
        let markdown = result
            .get(field)
            .and_then(Value::as_str)
            .ok_or_else(|| BrowserError::Protocol(format!("LP response omitted {field}")))?;
        let end = (max_bytes as usize).min(markdown.len());
        let mut end = end;
        while !markdown.is_char_boundary(end) {
            end -= 1;
        }
        Ok(Some(markdown[..end].to_owned()))
    }

    async fn page_status(&self) -> Result<super::BrowserPageStatus, BrowserError> {
        self.ensure_lp_supported()?;
        self.ensure_allowed().await?;
        let result = self
            .connection
            .send_in_session(
                Some(&self.session_id),
                "LP.getPageStatus",
                json!({}),
                LP_TIMEOUT,
            )
            .await
            .map_err(browser_error)?;
        Ok(super::BrowserPageStatus {
            http_status: result
                .get("httpStatus")
                .and_then(Value::as_u64)
                .and_then(|status| u16::try_from(status).ok()),
            bot_challenge: result
                .get("botChallenge")
                .and_then(Value::as_str)
                .map(str::to_owned),
            navigate_error: result
                .get("navigateError")
                .and_then(Value::as_str)
                .map(str::to_owned),
        })
    }

    async fn limit_loading(&self) -> Result<(), BrowserError> {
        self.ensure_lp_supported()?;
        self.ensure_allowed().await?;
        self.connection
            .send_in_session(
                Some(&self.session_id),
                "LP.configureLoading",
                json!({ "images": false, "media": false }),
                LP_TIMEOUT,
            )
            .await
            .map(|_| ())
            .map_err(browser_error)
    }

    async fn close(&self) {
        if !self.closed.swap(true, Ordering::AcqRel) {
            self.event_task.abort();
            self.dispose_context().await;
        }
    }
}

impl CdpBrowserSession {
    fn ensure_lp_supported(&self) -> Result<(), BrowserError> {
        if self.capabilities.lp {
            Ok(())
        } else {
            Err(BrowserError::Unavailable(
                "LP browser commands are not supported".into(),
            ))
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

async fn enable_request_interception(
    connection: &CdpConnection,
    session_id: &str,
    fetch_available: bool,
    fetch_continue_available: bool,
    role: BrowserRole,
    block_resources: &[ResourceKind],
) -> bool {
    let site_auth = role == BrowserRole::SiteAuth;
    if block_resources.is_empty() && !site_auth {
        return false;
    }
    if !fetch_available || (site_auth && !fetch_continue_available) {
        if site_auth {
            warn_site_auth_blocking_unavailable();
        } else {
            warn_resource_blocking_unavailable();
        }
        return false;
    }

    let patterns = if site_auth {
        // CDP URL patterns have no negative host matcher, so SiteAuth inspects every
        // request and continues only requests allowed by the session policy.
        vec![json!({ "urlPattern": "*", "requestStage": "Request" })]
    } else {
        block_resources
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
            .collect::<Vec<_>>()
    };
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
        if site_auth {
            warn_site_auth_blocking_unavailable();
        } else {
            warn_resource_blocking_unavailable();
        }
        return false;
    }
    true
}

#[allow(clippy::too_many_arguments)]
async fn dispatch_events(
    cdp_events: CdpEventReceiver,
    navigation_events: mpsc::Sender<CdpEvent>,
    connection: Arc<CdpConnection>,
    session_id: String,
    browser_context_id: String,
    fetch_enabled: bool,
    role: BrowserRole,
    allowed_hosts: Vec<String>,
    block_resources: Vec<ResourceKind>,
    host_violation: watch::Sender<Option<String>>,
    closed: Arc<AtomicBool>,
) {
    while let Some(event) = cdp_events.recv().await {
        if fetch_enabled && event.method == "Fetch.requestPaused" {
            if let Some(request_id) = event.params.get("requestId").and_then(Value::as_str) {
                let request = event.params.get("request");
                let request_url = request
                    .and_then(|request| request.get("url"))
                    .and_then(Value::as_str);
                let host = request_url.and_then(url_host);
                let blocked_host = role == BrowserRole::SiteAuth
                    && host
                        .as_ref()
                        .is_none_or(|host| !host_is_allowed(host, &allowed_hosts));
                let resource_type = event.params.get("resourceType").and_then(Value::as_str);
                let blocked_resource = resource_type.is_some_and(|resource_type| {
                    block_resources.iter().any(|resource| match resource {
                        ResourceKind::Image => resource_type == "Image",
                        ResourceKind::Media => resource_type == "Media",
                        ResourceKind::Font => resource_type == "Font",
                    })
                });
                if blocked_host || blocked_resource {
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
                    if failed.is_ok() && blocked_host && resource_type == Some("Document") {
                        let blocked_host = host.clone().unwrap_or_else(|| "invalid URL".into());
                        host_violation.send_replace(Some(blocked_host));
                        dispose_context_once(&connection, &browser_context_id, &closed).await;
                        break;
                    }
                    if failed.is_err() {
                        if blocked_host {
                            let blocked_host = host.clone().unwrap_or_else(|| "invalid URL".into());
                            host_violation.send_replace(Some(blocked_host));
                            dispose_context_once(&connection, &browser_context_id, &closed).await;
                            break;
                        } else {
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
                } else {
                    let continued = connection
                        .send_in_session(
                            Some(&session_id),
                            "Fetch.continueRequest",
                            json!({ "requestId": request_id }),
                            FETCH_TIMEOUT,
                        )
                        .await;
                    if continued.is_err() {
                        if role == BrowserRole::SiteAuth {
                            warn_site_auth_blocking_unavailable();
                        } else {
                            warn_resource_blocking_unavailable();
                        }
                    }
                }
            }
            continue;
        }
        if role == BrowserRole::SiteAuth
            && event.method == "Page.frameNavigated"
            && let Some(frame) = event.params.get("frame")
            && frame.get("parentId").and_then(Value::as_str).is_none()
            && let Some(url) = frame.get("url").and_then(Value::as_str)
            && url != "about:blank"
        {
            let host = url_host(url);
            if host
                .as_ref()
                .is_none_or(|host| !host_is_allowed(host, &allowed_hosts))
            {
                let host = host.unwrap_or_else(|| "invalid URL".into());
                host_violation.send_replace(Some(host.clone()));
                dispose_context_once(&connection, &browser_context_id, &closed).await;
                break;
            }
        }
        if !is_navigation_event(&event) {
            continue;
        }
        // Navigation events only matter while `navigate` waits; never let an idle session's
        // full buffer stall `Fetch.requestPaused` handling and host-policy checks.
        if let Err(mpsc::error::TrySendError::Closed(_)) = navigation_events.try_send(event) {
            break;
        }
    }
}

async fn dispose_context_once(
    connection: &CdpConnection,
    browser_context_id: &str,
    closed: &AtomicBool,
) {
    if !closed.swap(true, Ordering::AcqRel) {
        let _ = connection
            .send(
                "Target.disposeBrowserContext",
                json!({ "browserContextId": browser_context_id }),
                CLOSE_TIMEOUT,
            )
            .await;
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

fn warn_site_auth_blocking_unavailable() {
    let _ = warn_site_auth_blocking_unavailable_once(&SITE_AUTH_BLOCKING_UNAVAILABLE_LOGGED);
}

fn warn_site_auth_blocking_unavailable_once(logged: &AtomicBool) -> bool {
    if !logged.swap(true, Ordering::Relaxed) {
        tracing::warn!(
            "browser endpoint lacks Fetch request interception; SiteAuth can only block out-of-host navigation"
        );
        true
    } else {
        false
    }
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
    let mut params = json!({
        "name": cookie.name,
        "value": cookie.value,
        "domain": cookie.domain,
        "path": cookie.path,
        "secure": cookie.secure,
    });
    // CDP makes a session cookie by leaving `expires` out. obscura reads `expires: 0` as the
    // epoch and silently drops the cookie while still answering `success: true`.
    if cookie.expires > 0.0 {
        params["expires"] = json!(cookie.expires);
    }
    params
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
        CdpError::InvalidParams => {
            BrowserError::Protocol("invalid browser command parameters".into())
        }
    }
}

fn call_function_error(error: CdpError) -> BrowserError {
    match error {
        CdpError::Disconnected => BrowserError::Crashed,
        CdpError::Timeout => BrowserError::Timeout,
        CdpError::Protocol(_) => BrowserError::Protocol("browser function call failed".into()),
        CdpError::InvalidParams => BrowserError::Protocol("browser function call failed".into()),
    }
}

#[cfg(test)]
mod tests;
