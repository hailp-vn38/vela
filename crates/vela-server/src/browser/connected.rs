use std::{sync::Arc, time::Duration};

use reqwest::{Client, header::HOST};
use serde_json::Value;
use tokio::sync::Mutex;
use url::Url;

use super::{
    Browser, BrowserAvailability, BrowserError, BrowserRole, BrowserSession, CdpConnection,
    CdpError, SessionRequest, session::CdpBrowserSession,
};

const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(10);
const CAPABILITY_TIMEOUT: Duration = Duration::from_secs(3);
const CONTEXT_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct BrowserCapabilities {
    pub fetch: bool,
    pub fetch_continue_request: bool,
    pub lifecycle_events: bool,
    pub storage_cookies: bool,
    pub network_cookies: bool,
}

struct ConnectedState {
    connection: Arc<CdpConnection>,
    capabilities: BrowserCapabilities,
}

pub(super) struct ConnectedBrowser {
    endpoint: Url,
    client: Client,
    state: Mutex<Option<ConnectedState>>,
}

impl ConnectedBrowser {
    pub fn new(endpoint: &str) -> Result<Self, BrowserError> {
        let endpoint = Url::parse(endpoint)
            .map_err(|_| BrowserError::Unavailable("invalid browser endpoint".into()))?;
        if !matches!(endpoint.scheme(), "http" | "https") || endpoint.host_str().is_none() {
            return Err(BrowserError::Unavailable("invalid browser endpoint".into()));
        }
        let client = Client::builder()
            .timeout(DISCOVERY_TIMEOUT)
            .build()
            .map_err(|_| BrowserError::Unavailable("could not build browser HTTP client".into()))?;
        Ok(Self {
            endpoint,
            client,
            state: Mutex::new(None),
        })
    }

    async fn connection(&self) -> Result<(Arc<CdpConnection>, BrowserCapabilities), BrowserError> {
        let mut state = self.state.lock().await;
        if let Some(connected) = state.as_ref()
            && !connected.connection.is_closed()
        {
            return Ok((Arc::clone(&connected.connection), connected.capabilities));
        }

        let discovery_url = self
            .endpoint
            .join("json/version")
            .map_err(|_| BrowserError::Unavailable("invalid browser discovery URL".into()))?;
        let response = self
            .client
            .get(discovery_url)
            .header(HOST, self.host_header())
            .send()
            .await
            .map_err(|_| BrowserError::Unavailable("browser discovery failed".into()))?
            .error_for_status()
            .map_err(|_| BrowserError::Unavailable("browser discovery failed".into()))?;
        let discovery: Value = response
            .json()
            .await
            .map_err(|_| BrowserError::Protocol("invalid browser discovery response".into()))?;
        let discovered_url = discovery
            .get("webSocketDebuggerUrl")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                BrowserError::Protocol("missing webSocketDebuggerUrl in discovery response".into())
            })?;
        let websocket_url = self.websocket_url(discovered_url)?;
        let connection = CdpConnection::connect(websocket_url.as_str(), Some(&self.host_header()))
            .await
            .map_err(connection_error)?;

        cleanup_browser_contexts(&connection).await?;
        let capabilities = probe_capabilities(&connection).await;
        *state = Some(ConnectedState {
            connection: Arc::clone(&connection),
            capabilities,
        });
        Ok((connection, capabilities))
    }

    /// `localhost` plus the endpoint port: browsers that guard against DNS rebinding refuse a
    /// `Host` whose port differs from the one they listen on.
    fn host_header(&self) -> String {
        match self.endpoint.port_or_known_default() {
            Some(port) => format!("localhost:{port}"),
            None => "localhost".to_owned(),
        }
    }

    fn websocket_url(&self, discovered_url: &str) -> Result<Url, BrowserError> {
        let mut websocket_url = Url::parse(discovered_url)
            .map_err(|_| BrowserError::Protocol("invalid browser WebSocket URL".into()))?;
        let scheme = match self.endpoint.scheme() {
            "http" => "ws",
            "https" => "wss",
            _ => unreachable!("browser endpoint scheme checked by constructor"),
        };
        websocket_url
            .set_scheme(scheme)
            .map_err(|_| BrowserError::Protocol("invalid browser WebSocket scheme".into()))?;
        websocket_url
            .set_host(self.endpoint.host_str())
            .map_err(|_| BrowserError::Protocol("invalid browser WebSocket host".into()))?;
        websocket_url
            .set_port(self.endpoint.port_or_known_default())
            .map_err(|_| BrowserError::Protocol("invalid browser WebSocket port".into()))?;
        Ok(websocket_url)
    }
}

#[async_trait::async_trait]
impl Browser for ConnectedBrowser {
    fn availability(&self, _role: BrowserRole) -> BrowserAvailability {
        BrowserAvailability::Available
    }

    async fn open_session(
        &self,
        request: SessionRequest,
    ) -> Result<Arc<dyn BrowserSession>, BrowserError> {
        let (connection, capabilities) = self.connection().await?;
        let session =
            CdpBrowserSession::open_with_capabilities(connection, &request, capabilities).await?;
        Ok(session)
    }
}

async fn cleanup_browser_contexts(connection: &CdpConnection) -> Result<(), BrowserError> {
    let result = connection
        .send(
            "Target.getBrowserContexts",
            serde_json::json!({}),
            CONTEXT_TIMEOUT,
        )
        .await
        .map_err(protocol_error)?;
    let context_ids = result
        .get("browserContextIds")
        .and_then(Value::as_array)
        .ok_or_else(|| BrowserError::Protocol("missing browserContextIds".into()))?;
    for context_id in context_ids.iter().filter_map(Value::as_str) {
        connection
            .send(
                "Target.disposeBrowserContext",
                serde_json::json!({ "browserContextId": context_id }),
                CONTEXT_TIMEOUT,
            )
            .await
            .map_err(protocol_error)?;
    }
    Ok(())
}

async fn probe_capabilities(connection: &CdpConnection) -> BrowserCapabilities {
    let Ok(result) = connection
        .send(
            "Schema.getDomains",
            serde_json::json!({}),
            CAPABILITY_TIMEOUT,
        )
        .await
    else {
        return BrowserCapabilities::default();
    };
    capabilities_from_schema(&result)
}

fn capabilities_from_schema(result: &Value) -> BrowserCapabilities {
    BrowserCapabilities {
        fetch: schema_has_command(result, "Fetch", "enable")
            && schema_has_command(result, "Fetch", "failRequest"),
        fetch_continue_request: schema_has_command(result, "Fetch", "continueRequest"),
        lifecycle_events: schema_has_command(result, "Page", "setLifecycleEventsEnabled")
            && schema_has_event(result, "Page", "lifecycleEvent"),
        storage_cookies: schema_has_command(result, "Storage", "getCookies"),
        network_cookies: schema_has_command(result, "Network", "getCookies"),
    }
}

fn schema_has_command(result: &Value, domain_name: &str, command_name: &str) -> bool {
    result
        .get("domains")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|domain| domain.get("name").and_then(Value::as_str) == Some(domain_name))
        .and_then(|domain| domain.get("commands"))
        .and_then(Value::as_array)
        .is_some_and(|commands| {
            commands
                .iter()
                .any(|command| command.get("name").and_then(Value::as_str) == Some(command_name))
        })
}

fn schema_has_event(result: &Value, domain_name: &str, event_name: &str) -> bool {
    result
        .get("domains")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|domain| domain.get("name").and_then(Value::as_str) == Some(domain_name))
        .and_then(|domain| domain.get("events"))
        .and_then(Value::as_array)
        .is_some_and(|events| {
            events
                .iter()
                .any(|event| event.get("name").and_then(Value::as_str) == Some(event_name))
        })
}

fn connection_error(error: CdpError) -> BrowserError {
    match error {
        CdpError::Disconnected => BrowserError::Unavailable("browser connection failed".into()),
        CdpError::Timeout => BrowserError::Timeout,
        CdpError::Protocol(message) => BrowserError::Protocol(message),
        CdpError::JsException => BrowserError::JsException("JavaScript execution failed".into()),
    }
}

fn protocol_error(error: CdpError) -> BrowserError {
    match error {
        CdpError::Disconnected => BrowserError::Crashed,
        CdpError::Timeout => BrowserError::Timeout,
        CdpError::Protocol(message) => BrowserError::Protocol(message),
        CdpError::JsException => BrowserError::JsException("JavaScript execution failed".into()),
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod capability_tests {
    use serde_json::json;

    use super::{BrowserCapabilities, capabilities_from_schema};

    #[test]
    fn schema_probe_requires_the_specific_command_and_event() {
        let capabilities = capabilities_from_schema(&json!({
            "domains": [
                {"name": "Fetch", "commands": [{"name": "enable"}]},
                {
                    "name": "Page",
                    "commands": [{"name": "setLifecycleEventsEnabled"}],
                    "events": []
                },
                {"name": "Storage", "commands": [{"name": "clearData"}]},
                {"name": "Network", "commands": [{"name": "getCookies"}]}
            ]
        }));

        assert_eq!(
            capabilities,
            BrowserCapabilities {
                fetch: false,
                fetch_continue_request: false,
                lifecycle_events: false,
                storage_cookies: false,
                network_cookies: true,
            }
        );
    }

    #[test]
    fn schema_probe_detects_fetch_failure_and_continuation_separately() {
        let without_fail_request = capabilities_from_schema(&json!({
            "domains": [{"name": "Fetch", "commands": [{"name": "enable"}]}]
        }));
        let with_fail_request = capabilities_from_schema(&json!({
            "domains": [{
                "name": "Fetch",
                "commands": [{"name": "enable"}, {"name": "failRequest"}]
            }]
        }));
        let with_continue_request = capabilities_from_schema(&json!({
            "domains": [{
                "name": "Fetch",
                "commands": [
                    {"name": "enable"},
                    {"name": "failRequest"},
                    {"name": "continueRequest"}
                ]
            }]
        }));

        assert!(!without_fail_request.fetch);
        assert!(with_fail_request.fetch);
        assert!(!with_fail_request.fetch_continue_request);
        assert!(with_continue_request.fetch);
        assert!(with_continue_request.fetch_continue_request);
    }
}
