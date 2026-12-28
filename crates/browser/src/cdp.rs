use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc, oneshot, watch};
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{
        Message,
        client::IntoClientRequest,
        http::{HeaderValue, header::HOST},
        protocol::WebSocketConfig,
    },
};

const CDP_MAX_WS_PAYLOAD_BYTES: usize = 256 * 1024 * 1024;
const WRITER_QUEUE_CAPACITY: usize = 64;
const DEFAULT_EVENT_CAPACITY: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum CdpError {
    #[error("browser connection closed")]
    Disconnected,
    #[error("browser operation timed out")]
    Timeout,
    #[error("CDP command has invalid parameters")]
    InvalidParams,
    #[error("browser protocol error: {0}")]
    Protocol(String),
}

#[derive(Clone, PartialEq)]
pub(crate) struct CdpEvent {
    pub method: String,
    pub params: Value,
}

impl std::fmt::Debug for CdpEvent {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CdpEvent")
            .field("method", &self.method)
            .field("params", &"[REDACTED]")
            .finish()
    }
}

struct PendingCommand {
    method: String,
    response: oneshot::Sender<Result<Value, CdpError>>,
}

struct ConnectionState {
    closed: AtomicBool,
    pending: tokio::sync::Mutex<HashMap<u64, PendingCommand>>,
    events: EventHub,
    /// Target id → session id the engine attached on its own (`Target.attachedToTarget` without
    /// a parent session), for engines that auto-attach new pages.
    auto_attached: Mutex<HashMap<String, String>>,
    shutdown: watch::Sender<bool>,
}

impl ConnectionState {
    async fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.shutdown.send_replace(true);
        let pending = std::mem::take(&mut *self.pending.lock().await);
        for command in pending.into_values() {
            let _ = command.response.send(Err(CdpError::Disconnected));
        }
        self.events.close_all();
    }
}

pub(crate) struct CdpConnection {
    next_id: AtomicU64,
    tx: mpsc::Sender<String>,
    state: Arc<ConnectionState>,
}

impl CdpConnection {
    pub async fn connect(ws_url: &str, host: Option<&str>) -> Result<Arc<Self>, CdpError> {
        let mut request = ws_url
            .into_client_request()
            .map_err(|_| CdpError::Protocol("invalid browser WebSocket URL".into()))?;
        if let Some(host) = host {
            let host = HeaderValue::from_str(host)
                .map_err(|_| CdpError::Protocol("invalid browser Host header".into()))?;
            request.headers_mut().insert(HOST, host);
        }

        let mut ws_config = WebSocketConfig::default();
        ws_config.max_message_size = Some(CDP_MAX_WS_PAYLOAD_BYTES);
        ws_config.max_frame_size = Some(CDP_MAX_WS_PAYLOAD_BYTES);
        let (ws_stream, _) = connect_async_with_config(request, Some(ws_config), false)
            .await
            .map_err(|_| CdpError::Disconnected)?;
        let (mut sink, mut stream) = ws_stream.split();
        let (tx, mut rx) = mpsc::channel::<String>(WRITER_QUEUE_CAPACITY);
        let (shutdown, shutdown_rx) = watch::channel(false);
        let state = Arc::new(ConnectionState {
            closed: AtomicBool::new(false),
            pending: tokio::sync::Mutex::new(HashMap::new()),
            events: EventHub::default(),
            auto_attached: Mutex::new(HashMap::new()),
            shutdown,
        });

        let writer_state = Arc::clone(&state);
        let mut writer_shutdown = shutdown_rx.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    changed = writer_shutdown.changed() => {
                        if changed.is_err() || *writer_shutdown.borrow() {
                            break;
                        }
                    }
                    payload = rx.recv() => {
                        let Some(payload) = payload else { break; };
                        if sink.send(Message::Text(payload.into())).await.is_err() {
                            writer_state.close().await;
                            break;
                        }
                    }
                }
            }
        });

        let reader_state = Arc::clone(&state);
        let mut reader_shutdown = shutdown_rx;
        tokio::spawn(async move {
            // Stopping with the writer releases the socket; the browser would keep it otherwise.
            while let Some(frame) = tokio::select! {
                _ = reader_shutdown.changed() => None,
                frame = stream.next() => frame,
            } {
                match frame {
                    Ok(Message::Text(text)) => {
                        if let Ok(value) = serde_json::from_str::<Value>(&text) {
                            if let Some(id) = value.get("id").and_then(Value::as_u64) {
                                let pending = reader_state.pending.lock().await.remove(&id);
                                if let Some(command) = pending {
                                    let result = match value.get("error") {
                                        Some(error) => {
                                            let code = error.get("code").and_then(Value::as_i64);
                                            let error_name =
                                                error.get("message").and_then(Value::as_str);
                                            if code == Some(-31998)
                                                && error_name.is_some_and(|name| {
                                                    name.starts_with("InvalidParams")
                                                })
                                            {
                                                Err(CdpError::InvalidParams)
                                            } else {
                                                let message = if code == Some(-32601) {
                                                    format!(
                                                        "CDP command {} is unsupported",
                                                        command.method
                                                    )
                                                } else {
                                                    format!("CDP command {} failed", command.method)
                                                };
                                                Err(CdpError::Protocol(message))
                                            }
                                        }
                                        None => {
                                            Ok(value.get("result").cloned().unwrap_or(Value::Null))
                                        }
                                    };
                                    let _ = command.response.send(result);
                                }
                            } else if let (Some(session_id), Some(method)) = (
                                value.get("sessionId").and_then(Value::as_str),
                                value.get("method").and_then(Value::as_str),
                            ) {
                                reader_state.events.publish(
                                    session_id,
                                    CdpEvent {
                                        method: method.to_string(),
                                        params: value.get("params").cloned().unwrap_or(Value::Null),
                                    },
                                );
                            } else if value.get("method").and_then(Value::as_str)
                                == Some("Target.attachedToTarget")
                                && let (Some(target_id), Some(session_id)) = (
                                    value
                                        .pointer("/params/targetInfo/targetId")
                                        .and_then(Value::as_str),
                                    value.pointer("/params/sessionId").and_then(Value::as_str),
                                )
                            {
                                reader_state
                                    .auto_attached
                                    .lock()
                                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                                    .entry(target_id.to_owned())
                                    .or_insert_with(|| session_id.to_owned());
                            }
                        }
                    }
                    Ok(Message::Close(_)) | Err(_) => break,
                    _ => {}
                }
            }
            reader_state.close().await;
        });

        Ok(Arc::new(Self {
            next_id: AtomicU64::new(1),
            tx,
            state,
        }))
    }

    pub async fn send(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, CdpError> {
        self.send_in_session(None, method, params, timeout).await
    }

    pub async fn send_in_session(
        &self,
        session_id: Option<&str>,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, CdpError> {
        if self.state.closed.load(Ordering::Acquire) {
            return Err(CdpError::Disconnected);
        }

        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (response, receiver) = oneshot::channel();
        self.state.pending.lock().await.insert(
            id,
            PendingCommand {
                method: method.to_string(),
                response,
            },
        );
        if self.state.closed.load(Ordering::Acquire) {
            self.state.pending.lock().await.remove(&id);
            return Err(CdpError::Disconnected);
        }

        let mut command = json!({"id": id, "method": method, "params": params});
        if let Some(session_id) = session_id {
            command["sessionId"] = Value::String(session_id.to_string());
        }
        let deadline = tokio::time::Instant::now() + timeout;
        match tokio::time::timeout_at(deadline, self.tx.send(command.to_string())).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) => {
                self.state.pending.lock().await.remove(&id);
                return Err(CdpError::Disconnected);
            }
            Err(_) => {
                self.state.pending.lock().await.remove(&id);
                return Err(CdpError::Timeout);
            }
        }

        match tokio::time::timeout_at(deadline, receiver).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(CdpError::Disconnected),
            Err(_) => {
                self.state.pending.lock().await.remove(&id);
                Err(CdpError::Timeout)
            }
        }
    }

    pub fn subscribe_events(&self, session_id: &str) -> CdpEventReceiver {
        self.state
            .events
            .subscribe(session_id, DEFAULT_EVENT_CAPACITY)
    }

    #[cfg(test)]
    pub fn subscribe_events_with_capacity(
        &self,
        session_id: &str,
        capacity: usize,
    ) -> CdpEventReceiver {
        self.state.events.subscribe(session_id, capacity)
    }

    /// Takes the session the engine attached to `target_id` by itself, if it announced one.
    pub fn take_auto_attached_session(&self, target_id: &str) -> Option<String> {
        self.state
            .auto_attached
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(target_id)
    }

    pub fn is_closed(&self) -> bool {
        self.state.closed.load(Ordering::Acquire)
    }
}

impl Drop for CdpConnection {
    fn drop(&mut self) {
        self.state.closed.store(true, Ordering::Release);
        self.state.shutdown.send_replace(true);
    }
}

#[derive(Clone, Default)]
struct EventHub {
    queues: Arc<Mutex<HashMap<String, Weak<EventQueue>>>>,
}

impl EventHub {
    fn subscribe(&self, session_id: &str, capacity: usize) -> CdpEventReceiver {
        let mut queues = self
            .queues
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        queues.retain(|_, queue| queue.strong_count() > 0);
        let queue = queues
            .get(session_id)
            .and_then(Weak::upgrade)
            .unwrap_or_else(|| {
                let queue = Arc::new(EventQueue::new(capacity));
                queues.insert(session_id.to_string(), Arc::downgrade(&queue));
                queue
            });
        CdpEventReceiver { queue }
    }

    fn publish(&self, session_id: &str, event: CdpEvent) {
        let mut queues = self
            .queues
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let queue = queues.get(session_id).and_then(Weak::upgrade);
        if queue.is_none() {
            queues.remove(session_id);
        }
        if let Some(queue) = queue {
            queue.push(event);
        }
    }

    fn close_all(&self) {
        let queues: Vec<_> = self
            .queues
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .values()
            .filter_map(Weak::upgrade)
            .collect();
        for queue in queues {
            queue.close();
        }
    }
}

struct EventQueueState {
    events: VecDeque<CdpEvent>,
    closed: bool,
}

struct EventQueue {
    capacity: usize,
    state: Mutex<EventQueueState>,
    ready: Notify,
    dropped: AtomicU64,
}

impl EventQueue {
    fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            state: Mutex::new(EventQueueState {
                events: VecDeque::new(),
                closed: false,
            }),
            ready: Notify::new(),
            dropped: AtomicU64::new(0),
        }
    }

    fn push(&self, event: CdpEvent) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.closed {
            return;
        }
        if state.events.len() == self.capacity {
            state.events.pop_front();
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
        state.events.push_back(event);
        drop(state);
        self.ready.notify_one();
    }

    fn close(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.closed = true;
        drop(state);
        self.ready.notify_waiters();
    }

    async fn recv(&self) -> Option<CdpEvent> {
        loop {
            let notified = self.ready.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let mut state = self
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if let Some(event) = state.events.pop_front() {
                    return Some(event);
                }
                if state.closed {
                    return None;
                }
            }
            notified.await;
        }
    }
}

pub(crate) struct CdpEventReceiver {
    queue: Arc<EventQueue>,
}

impl CdpEventReceiver {
    pub async fn recv(&self) -> Option<CdpEvent> {
        self.queue.recv().await
    }

    #[cfg(test)]
    pub fn dropped_events(&self) -> u64 {
        self.queue.dropped.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests;
