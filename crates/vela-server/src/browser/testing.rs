use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use serde_json::Value;

use super::{
    Browser, BrowserAvailability, BrowserCookie, BrowserError, BrowserPageStatus, BrowserRole,
    BrowserSession, PageLoad, ResourceKind, SessionRequest, WaitUntil,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FakeCall {
    OpenSession {
        role: BrowserRole,
        cookie_count: usize,
        block_resources: Vec<ResourceKind>,
        allowed_hosts: Vec<String>,
    },
    Navigate {
        url: String,
        wait: WaitUntil,
        timeout: Duration,
    },
    EvaluateJson {
        expression: String,
        await_promise: bool,
        timeout: Duration,
    },
    CallFunction {
        function_declaration: String,
        argument_count: usize,
        timeout: Duration,
    },
    Cookies {
        urls: Vec<String>,
    },
    PageMarkdown {
        selector: Option<String>,
        max_bytes: u32,
    },
    PageStatus,
    LimitLoading,
    Close,
}

#[derive(Clone, Default)]
pub struct FakeBrowser {
    state: Arc<Mutex<FakeState>>,
}

#[derive(Default)]
struct FakeState {
    calls: Vec<FakeCall>,
    open_error: Option<BrowserError>,
    navigate_delay: Option<Duration>,
    navigate_result: Option<Result<PageLoad, BrowserError>>,
    evaluate_result: Option<Result<Value, BrowserError>>,
    call_function_result: Option<Result<Value, BrowserError>>,
    cookies_result: Option<Result<Vec<BrowserCookie>, BrowserError>>,
    page_markdown_result: Option<Result<Option<String>, BrowserError>>,
    page_status_result: Option<Result<BrowserPageStatus, BrowserError>>,
    limit_loading_result: Option<Result<(), BrowserError>>,
}

impl FakeBrowser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn calls(&self) -> Vec<FakeCall> {
        self.state.lock().expect("fake browser state").calls.clone()
    }

    pub fn set_open_error(&self, error: BrowserError) {
        self.state.lock().expect("fake browser state").open_error = Some(error);
    }

    pub fn set_navigate_result(&self, result: Result<PageLoad, BrowserError>) {
        self.state
            .lock()
            .expect("fake browser state")
            .navigate_result = Some(result);
    }

    pub fn set_navigate_delay(&self, delay: Duration) {
        self.state
            .lock()
            .expect("fake browser state")
            .navigate_delay = Some(delay);
    }

    pub fn set_evaluate_json_result(&self, result: Result<Value, BrowserError>) {
        self.state
            .lock()
            .expect("fake browser state")
            .evaluate_result = Some(result);
    }

    pub fn set_call_function_result(&self, result: Result<Value, BrowserError>) {
        self.state
            .lock()
            .expect("fake browser state")
            .call_function_result = Some(result);
    }

    pub fn set_cookies_result(&self, result: Result<Vec<BrowserCookie>, BrowserError>) {
        self.state
            .lock()
            .expect("fake browser state")
            .cookies_result = Some(result);
    }

    pub fn set_page_markdown_result(&self, result: Result<Option<String>, BrowserError>) {
        self.state
            .lock()
            .expect("fake browser state")
            .page_markdown_result = Some(result);
    }

    pub fn set_page_status_result(&self, result: Result<BrowserPageStatus, BrowserError>) {
        self.state
            .lock()
            .expect("fake browser state")
            .page_status_result = Some(result);
    }

    pub fn set_limit_loading_result(&self, result: Result<(), BrowserError>) {
        self.state
            .lock()
            .expect("fake browser state")
            .limit_loading_result = Some(result);
    }
}

#[async_trait::async_trait]
impl Browser for FakeBrowser {
    fn availability(&self, _role: BrowserRole) -> BrowserAvailability {
        BrowserAvailability::Available
    }

    async fn open_session(
        &self,
        request: SessionRequest,
    ) -> Result<Arc<dyn BrowserSession>, BrowserError> {
        let mut state = self.state.lock().expect("fake browser state");
        state.calls.push(FakeCall::OpenSession {
            role: request.role,
            cookie_count: request.cookies.len(),
            block_resources: request.block_resources,
            allowed_hosts: request.allowed_hosts,
        });
        if let Some(error) = state.open_error.clone() {
            return Err(error);
        }
        drop(state);
        Ok(Arc::new(FakeSession {
            state: Arc::clone(&self.state),
        }))
    }
}

struct FakeSession {
    state: Arc<Mutex<FakeState>>,
}

#[async_trait::async_trait]
impl BrowserSession for FakeSession {
    async fn navigate(
        &self,
        url: &str,
        wait: WaitUntil,
        timeout: Duration,
    ) -> Result<PageLoad, BrowserError> {
        let (delay, result) = {
            let mut state = self.state.lock().expect("fake browser state");
            state.calls.push(FakeCall::Navigate {
                url: url.to_string(),
                wait,
                timeout,
            });
            (
                state.navigate_delay,
                state.navigate_result.clone().unwrap_or_else(|| {
                    Ok(PageLoad {
                        http_status: None,
                        final_url: url.to_string(),
                    })
                }),
            )
        };
        if let Some(delay) = delay {
            tokio::time::sleep(delay).await;
        }
        result
    }

    async fn evaluate_json(
        &self,
        expression: &str,
        await_promise: bool,
        timeout: Duration,
    ) -> Result<Value, BrowserError> {
        let mut state = self.state.lock().expect("fake browser state");
        state.calls.push(FakeCall::EvaluateJson {
            expression: expression.to_string(),
            await_promise,
            timeout,
        });
        state.evaluate_result.clone().unwrap_or(Ok(Value::Null))
    }

    async fn call_function(
        &self,
        function_declaration: &str,
        args: Vec<Value>,
        timeout: Duration,
    ) -> Result<Value, BrowserError> {
        let mut state = self.state.lock().expect("fake browser state");
        state.calls.push(FakeCall::CallFunction {
            function_declaration: function_declaration.to_string(),
            argument_count: args.len(),
            timeout,
        });
        state
            .call_function_result
            .clone()
            .unwrap_or(Ok(Value::Null))
    }

    async fn cookies(&self, urls: &[&str]) -> Result<Vec<BrowserCookie>, BrowserError> {
        let mut state = self.state.lock().expect("fake browser state");
        state.calls.push(FakeCall::Cookies {
            urls: urls.iter().map(|url| (*url).to_string()).collect(),
        });
        state
            .cookies_result
            .clone()
            .unwrap_or_else(|| Ok(Vec::new()))
    }

    async fn page_markdown(
        &self,
        selector: Option<&str>,
        max_bytes: u32,
    ) -> Result<Option<String>, BrowserError> {
        let mut state = self.state.lock().expect("fake browser state");
        state.calls.push(FakeCall::PageMarkdown {
            selector: selector.map(str::to_owned),
            max_bytes,
        });
        state
            .page_markdown_result
            .clone()
            .unwrap_or_else(|| Ok(None))
    }

    async fn page_status(&self) -> Result<BrowserPageStatus, BrowserError> {
        let mut state = self.state.lock().expect("fake browser state");
        state.calls.push(FakeCall::PageStatus);
        state
            .page_status_result
            .clone()
            .unwrap_or_else(|| Ok(BrowserPageStatus::default()))
    }

    async fn limit_loading(&self) -> Result<(), BrowserError> {
        let mut state = self.state.lock().expect("fake browser state");
        state.calls.push(FakeCall::LimitLoading);
        state.limit_loading_result.clone().unwrap_or(Ok(()))
    }

    async fn close(&self) {
        self.state
            .lock()
            .expect("fake browser state")
            .calls
            .push(FakeCall::Close);
    }
}
