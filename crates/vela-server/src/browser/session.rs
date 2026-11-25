use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use serde_json::{Value, json};

use super::{
    BrowserCapabilities, BrowserCookie, BrowserError, BrowserSession, CdpConnection, CdpError,
    CdpEvent, CdpEventReceiver, CookieParam, PageLoad, SameSite, SessionRequest, WaitUntil,
};
use crate::config::SecretString;

const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);
const COOKIE_TIMEOUT: Duration = Duration::from_secs(5);

pub(in crate::browser) struct CdpBrowserSession {
    connection: Arc<CdpConnection>,
    browser_context_id: String,
    session_id: String,
    _events: CdpEventReceiver,
    _capabilities: BrowserCapabilities,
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
        let _ = (
            request.role,
            &request.block_resources,
            &request.allowed_hosts,
        );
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

        Ok(Arc::new(Self {
            connection,
            browser_context_id,
            session_id,
            _events: events,
            _capabilities: capabilities,
            closed: AtomicBool::new(false),
        }))
    }

    pub async fn next_event(&self) -> Option<CdpEvent> {
        self._events.recv().await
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
        _wait: WaitUntil,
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
            http_status: None,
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
            self.dispose_context().await;
        }
    }
}

impl Drop for CdpBrowserSession {
    fn drop(&mut self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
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
