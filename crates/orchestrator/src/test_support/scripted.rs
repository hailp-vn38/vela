//! Scripted `ModelGateway` for behavioural tests: replies follow a queue, every request is recorded.
use crate::{
    GatewayError, ModelGateway, ModelProvider, ModelRequest, ModelResponse, ModelRole,
    ModelToolCall, ModelUsage, StreamEvent, StreamSink,
};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

type Responder = Box<dyn Fn(&ModelRequest) -> Result<ModelResponse, GatewayError> + Send + Sync>;

enum Step {
    Fixed(Result<ModelResponse, GatewayError>),
    Dynamic(Responder),
    Streamed(Vec<StreamEvent>, Result<ModelResponse, GatewayError>),
    Delayed(Duration, Result<ModelResponse, GatewayError>),
}

struct State {
    script: VecDeque<Step>,
    requests: Vec<ModelRequest>,
    emitted: Vec<StreamEvent>,
    summaries: VecDeque<Result<String, GatewayError>>,
}

/// Answers from a script; with an empty script it echoes `echo: <last user message>`.
pub struct ScriptedGateway {
    provider: String,
    fingerprint: Mutex<String>,
    state: Mutex<State>,
    gate: watch::Sender<bool>,
}

fn response(text: impl Into<String>, reason: &str, calls: Vec<ModelToolCall>) -> ModelResponse {
    ModelResponse {
        text: text.into(),
        finish_reason: reason.into(),
        tool_calls: calls,
        usage: None,
    }
}

impl ScriptedGateway {
    /// Gateway exposing a single provider named `fake`.
    pub fn new() -> Arc<Self> {
        Self::with_provider("fake")
    }

    pub fn with_provider(id: &str) -> Arc<Self> {
        Arc::new(Self {
            provider: id.into(),
            fingerprint: Mutex::new("scripted".into()),
            state: Mutex::new(State {
                script: VecDeque::new(),
                requests: Vec::new(),
                emitted: Vec::new(),
                summaries: VecDeque::new(),
            }),
            gate: watch::channel(true).0,
        })
    }

    /// Provider fingerprint reported from now on (routing identity of the provider).
    pub fn set_fingerprint(&self, fingerprint: &str) {
        *self.fingerprint.lock().unwrap_or_else(|p| p.into_inner()) = fingerprint.into();
    }

    pub fn push_text(&self, text: impl Into<String>) {
        self.push_response(response(text, "end_turn", Vec::new()));
    }

    pub fn push_text_with_usage(&self, text: impl Into<String>, input: u64, output: u64) {
        let mut r = response(text, "end_turn", Vec::new());
        r.usage = Some(ModelUsage {
            input_tokens: Some(input),
            output_tokens: Some(output),
        });
        self.push_response(r);
    }

    /// Tool-call response: `(provider call id, tool name, arguments)`.
    pub fn push_tool_calls(
        &self,
        text: impl Into<String>,
        calls: Vec<(&str, &str, serde_json::Value)>,
    ) {
        let calls = calls
            .into_iter()
            .map(|(id, name, arguments)| ModelToolCall {
                id: id.into(),
                name: name.into(),
                arguments,
                signature: None,
            })
            .collect();
        self.push_response(response(text, "tool_use", calls));
    }

    pub fn push_stream_text(&self, fragments: &[&str]) {
        let events = fragments
            .iter()
            .map(|f| StreamEvent::TextDelta((*f).to_owned()))
            .collect();
        let done = response(fragments.concat(), "end_turn", Vec::new());
        self.state()
            .script
            .push_back(Step::Streamed(events, Ok(done)));
    }

    /// Stream `events` as preview, then answer with `reply`.
    pub fn push_response_streamed(&self, events: Vec<StreamEvent>, reply: ModelResponse) {
        self.state()
            .script
            .push_back(Step::Streamed(events, Ok(reply)));
    }

    pub fn push_stream_failure(&self, events: Vec<StreamEvent>, error: GatewayError) {
        self.state()
            .script
            .push_back(Step::Streamed(events, Err(error)));
    }

    /// Reply after `delay` on the tokio clock (controllable with `time::pause`).
    pub fn push_delayed(&self, delay: Duration, reply: ModelResponse) {
        self.state()
            .script
            .push_back(Step::Delayed(delay, Ok(reply)));
    }

    pub fn push_response(&self, reply: ModelResponse) {
        self.state().script.push_back(Step::Fixed(Ok(reply)));
    }

    pub fn push_error(&self, error: GatewayError) {
        self.state().script.push_back(Step::Fixed(Err(error)));
    }

    pub fn push_errors(&self, count: usize, error: GatewayError) {
        for _ in 0..count {
            self.push_error(error);
        }
    }

    pub fn push_with(&self, f: impl Fn(&ModelRequest) -> ModelResponse + Send + Sync + 'static) {
        let step = Step::Dynamic(Box::new(move |req| Ok(f(req))));
        self.state().script.push_back(step);
    }

    /// Result of the next compaction summary call (default `SUMMARY: condensed`).
    pub fn push_summary(&self, result: Result<&str, GatewayError>) {
        self.state().summaries.push_back(result.map(str::to_owned));
    }

    /// Whether a request is the summary step of compaction rather than an agent step.
    pub fn is_summary_request(request: &ModelRequest) -> bool {
        request.system == crate::run::SUMMARY_SYSTEM
    }

    /// Agent requests only (no summaries).
    pub fn agent_requests(&self) -> Vec<ModelRequest> {
        let all = self.requests();
        all.into_iter()
            .filter(|r| !Self::is_summary_request(r))
            .collect()
    }

    /// Compaction summary requests only.
    pub fn summary_requests(&self) -> Vec<ModelRequest> {
        let all = self.requests();
        all.into_iter().filter(Self::is_summary_request).collect()
    }

    /// Reply computed from the request when the gateway is called.
    pub fn push_result_with(
        &self,
        f: impl Fn(&ModelRequest) -> Result<ModelResponse, GatewayError> + Send + Sync + 'static,
    ) {
        self.state().script.push_back(Step::Dynamic(Box::new(f)));
    }

    /// Later calls block (after being recorded) until [`Self::release`].
    pub fn hold(&self) {
        self.gate.send_replace(false);
    }

    pub fn release(&self) {
        self.gate.send_replace(true);
    }

    pub fn requests(&self) -> Vec<ModelRequest> {
        self.state().requests.clone()
    }

    pub fn call_count(&self) -> usize {
        self.state().requests.len()
    }

    pub fn emitted_events(&self) -> Vec<StreamEvent> {
        self.state().emitted.clone()
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }
}

#[async_trait::async_trait]
impl ModelGateway for ScriptedGateway {
    fn providers(&self) -> Vec<ModelProvider> {
        let fingerprint = self
            .fingerprint
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        vec![ModelProvider::new(self.provider.clone(), fingerprint)]
    }

    async fn complete(
        &self,
        request: &ModelRequest,
        cancel: &CancellationToken,
        sink: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        self.state().requests.push(request.clone());
        let mut open = self.gate.subscribe();
        while !*open.borrow() {
            tokio::select! {
                () = cancel.cancelled() => return Err(GatewayError::Cancelled),
                changed = open.changed() => if changed.is_err() { break },
            }
        }
        if cancel.is_cancelled() {
            return Err(GatewayError::Cancelled);
        }
        if Self::is_summary_request(request) {
            let next = self.state().summaries.pop_front();
            return next
                .unwrap_or_else(|| Ok("SUMMARY: condensed".to_owned()))
                .map(|text| response(text, "end_turn", Vec::new()));
        }
        let next = self.state().script.pop_front();
        match next {
            Some(Step::Fixed(result)) => result,
            Some(Step::Dynamic(responder)) => responder(request),
            Some(Step::Streamed(events, result)) => {
                for event in events {
                    self.state().emitted.push(event.clone());
                    sink(event);
                }
                result
            }
            Some(Step::Delayed(delay, result)) => tokio::select! {
                () = cancel.cancelled() => Err(GatewayError::Cancelled),
                () = tokio::time::sleep(delay) => result,
            },
            None => {
                let last_user = request
                    .messages
                    .iter()
                    .rev()
                    .find(|m| m.role == ModelRole::User)
                    .map(|m| m.text.as_str())
                    .unwrap_or_default();
                Ok(response(
                    format!("echo: {last_user}"),
                    "end_turn",
                    Vec::new(),
                ))
            }
        }
    }
}
