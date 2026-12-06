//! Transport-independent Knowledge (LLM Wiki) MCP authority, schema sanitization, runtime settings,
//! token management, and tool dispatch.

mod admin;
mod host;
mod settings;
mod staging;
#[cfg(test)]
mod tests;
pub(crate) mod voice_view;

pub(crate) use admin::KnowledgeMcpAdmin;
pub(crate) use settings::{
    KnowledgeMcpAccess, KnowledgeMcpAdminError, KnowledgeMcpTokenEntry, KnowledgeMcpTokenSummary,
    UpdateKnowledgeMcpInput, persisted_settings_exist,
};

use crate::{
    config::WikiMcpConfig,
    providers::llm::ToolDefinition,
    tools::outcome::{FailureClass, ToolFailure, ToolSource},
};
use serde_json::Value;
use settings::{
    CALL_TIMEOUT_MS_RANGE, CONCURRENCY_RANGE, PersistedKnowledgeMcpSettings, RESULT_CHARS_RANGE,
    SETTINGS_FILENAME, constant_time_eq, load_or_seed_settings,
};
pub(crate) use staging::{
    add_to_sources_tool_definition, bound_result_chars, execute_add_to_sources,
    normalize_wiki_markdown_tables, normalize_wiki_tool_arguments, sanitize_schema_node,
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, RwLock,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::sync::Notify;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use wiki::{
    Access as ToolAccess, CallCtx as ToolCallCtx, Policy as ToolPolicy, ReadBudget, ToolError,
    Wiki, WikiError,
};

/// Per-request execution context for Knowledge MCP tool calls.
#[derive(Clone)]
pub(crate) struct KnowledgeToolContext {
    pub access: KnowledgeMcpAccess,
    pub cancellation: CancellationToken,
    pub deadline: Instant,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum KnowledgeToolError {
    Denied,
    InvalidArguments(String),
    ExecutionFailed(String),
    Unavailable,
    Cancelled,
    Timeout,
    ReadOnly,
}

impl KnowledgeToolError {
    pub(crate) fn tool_failure(&self) -> Option<ToolFailure> {
        let class = match self {
            Self::Denied => FailureClass::Denied,
            Self::Unavailable => FailureClass::Unavailable,
            Self::Cancelled => FailureClass::Cancelled,
            Self::Timeout => FailureClass::Timeout,
            Self::ReadOnly => FailureClass::ReadOnly,
            Self::ExecutionFailed(_) => FailureClass::Error,
            Self::InvalidArguments(_) => return None,
        };
        Some(ToolFailure::source(ToolSource::Knowledge, class))
    }
}

impl std::fmt::Display for KnowledgeToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidArguments(message) => write!(f, "invalid_arguments: {message}"),
            Self::ExecutionFailed(message) => write!(
                f,
                "{}: {message}",
                ToolFailure::source(ToolSource::Knowledge, FailureClass::Error).code()
            ),
            error => f.write_str(
                error
                    .tool_failure()
                    .expect("source-specific knowledge failure")
                    .code(),
            ),
        }
    }
}

impl std::error::Error for KnowledgeToolError {}

impl From<WikiError> for KnowledgeToolError {
    fn from(err: WikiError) -> Self {
        match err {
            WikiError::ReadOnly => Self::ReadOnly,
            WikiError::InvalidPath(message) => Self::InvalidArguments(message),
            other => Self::ExecutionFailed(other.to_string()),
        }
    }
}

/// RAII concurrency guard enforcing the live `max_concurrency` limit on `/mcp/knowledge`.
pub(crate) struct KnowledgeConcurrencyPermit {
    active_requests: Arc<AtomicUsize>,
}

impl Drop for KnowledgeConcurrencyPermit {
    fn drop(&mut self) {
        self.active_requests.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Clone)]
pub(crate) struct KnowledgeMcp {
    shared: Arc<KnowledgeMcpShared>,
}

pub(crate) struct KnowledgeMcpShared {
    wiki: Wiki,
    autoflow_notify: Option<Arc<Notify>>,
    settings: RwLock<PersistedKnowledgeMcpSettings>,
    store_path: Option<PathBuf>,
    active_requests: Arc<AtomicUsize>,
    write_gate: Arc<crate::app::KnowledgeWriteGate>,
}

pub(crate) struct KnowledgeMcpHandles {
    pub(crate) mcp: Arc<KnowledgeMcp>,
    pub(crate) admin: Arc<KnowledgeMcpAdmin>,
}

impl std::ops::Deref for KnowledgeMcp {
    type Target = KnowledgeMcpShared;

    fn deref(&self) -> &Self::Target {
        &self.shared
    }
}

impl KnowledgeMcp {
    #[cfg(test)]
    pub(crate) fn new(
        engine: Arc<llm_wiki::WikiEngine>,
        autoflow_notify: Option<Arc<Notify>>,
        allow_write: bool,
        max_result_chars: usize,
    ) -> Self {
        let cfg = WikiMcpConfig {
            enabled: true,
            path: "/mcp/knowledge".to_string(),
            allow_write,
            token: String::new(),
            read_token: String::new(),
            write_token: String::new(),
            max_concurrency: 16,
            call_timeout_ms: 30_000,
            max_result_chars: max_result_chars
                .clamp(*RESULT_CHARS_RANGE.start(), *RESULT_CHARS_RANGE.end()),
        };
        let wiki = Wiki::builder(wiki::WikiConfig::new(&engine.config().data_root))
            .open()
            .expect("test WikiEngine fixture vault should open");
        Self::from_config(
            wiki,
            Arc::new(crate::app::KnowledgeWriteGate::default()),
            autoflow_notify,
            &cfg,
            None,
        )
    }

    #[cfg(test)]
    pub(crate) fn from_config(
        wiki: Wiki,
        write_gate: Arc<crate::app::KnowledgeWriteGate>,
        autoflow_notify: Option<Arc<Notify>>,
        cfg: &WikiMcpConfig,
        store_dir: Option<&Path>,
    ) -> Self {
        Self::from_config_pair(wiki, write_gate, autoflow_notify, cfg, store_dir)
            .mcp
            .as_ref()
            .clone()
    }

    pub(crate) fn from_config_pair(
        wiki: Wiki,
        write_gate: Arc<crate::app::KnowledgeWriteGate>,
        autoflow_notify: Option<Arc<Notify>>,
        cfg: &WikiMcpConfig,
        store_dir: Option<&Path>,
    ) -> KnowledgeMcpHandles {
        let store_path = store_dir.map(|d| d.join(SETTINGS_FILENAME));
        let settings = load_or_seed_settings(cfg, store_path.as_ref());

        let shared = Arc::new(KnowledgeMcpShared {
            wiki,
            autoflow_notify,
            settings: RwLock::new(settings),
            store_path,
            active_requests: Arc::new(AtomicUsize::new(0)),
            write_gate,
        });
        KnowledgeMcpHandles {
            mcp: Arc::new(KnowledgeMcp {
                shared: Arc::clone(&shared),
            }),
            admin: Arc::new(KnowledgeMcpAdmin { shared }),
        }
    }

    pub(crate) fn is_enabled(&self) -> bool {
        self.settings.read().expect("settings lock").enabled
    }

    pub(crate) fn max_concurrency(&self) -> usize {
        self.settings
            .read()
            .expect("settings lock")
            .max_concurrency
            .clamp(*CONCURRENCY_RANGE.start(), *CONCURRENCY_RANGE.end())
    }

    pub(crate) fn try_acquire_permit(&self) -> Option<KnowledgeConcurrencyPermit> {
        let limit = self.max_concurrency();
        let mut current = self.active_requests.load(Ordering::Acquire);
        loop {
            if current >= limit {
                return None;
            }
            match self.active_requests.compare_exchange_weak(
                current,
                current + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    return Some(KnowledgeConcurrencyPermit {
                        active_requests: Arc::clone(&self.active_requests),
                    });
                }
                Err(actual) => current = actual,
            }
        }
    }

    pub(crate) fn verify_token(&self, presented: &str) -> Option<KnowledgeToolContext> {
        let presented = presented.trim();
        if presented.is_empty() || presented.len() > 4096 {
            return None;
        }
        let guard = self.settings.read().expect("settings lock");
        if !guard.enabled {
            return None;
        }

        let mut matched_access: Option<KnowledgeMcpAccess> = None;
        for entry in &guard.tokens {
            if constant_time_eq(presented.as_bytes(), entry.token.as_bytes()) {
                matched_access = Some(match entry.access {
                    KnowledgeMcpAccess::ReadWrite if guard.allow_write => {
                        KnowledgeMcpAccess::ReadWrite
                    }
                    _ => KnowledgeMcpAccess::ReadOnly,
                });
                if matched_access == Some(KnowledgeMcpAccess::ReadWrite) {
                    break;
                }
            }
        }

        let access = matched_access?;
        let timeout = Duration::from_millis(
            guard
                .call_timeout_ms
                .clamp(*CALL_TIMEOUT_MS_RANGE.start(), *CALL_TIMEOUT_MS_RANGE.end()),
        );
        Some(KnowledgeToolContext {
            access,
            cancellation: CancellationToken::new(),
            deadline: Instant::now() + timeout,
        })
    }

    pub(crate) fn effective_write_allowed(&self, ctx: &KnowledgeToolContext) -> bool {
        let allow_write = self.settings.read().expect("settings lock").allow_write;
        allow_write && ctx.access == KnowledgeMcpAccess::ReadWrite
    }

    /// The catalog policy for this caller: live settings, write only when the caller may.
    fn tool_policy(&self, allow_write: bool) -> ToolPolicy {
        let max_result_chars = self
            .settings
            .read()
            .expect("settings lock")
            .max_result_chars
            .clamp(*RESULT_CHARS_RANGE.start(), *RESULT_CHARS_RANGE.end());
        let mut policy = ToolPolicy {
            allow_write,
            max_result_chars,
            ..ToolPolicy::mcp_default()
        };
        if !allow_write {
            // Read-only clients never saw these: each has a mode that writes the vault.
            policy.hidden.extend(["wiki_lint", "wiki_log", "wiki_schema"]);
        }
        policy
    }

    pub(crate) fn list_tools(&self, ctx: &KnowledgeToolContext) -> Vec<ToolDefinition> {
        let allow_write = self.effective_write_allowed(ctx);
        let policy = self.tool_policy(allow_write);
        let mut tools: Vec<ToolDefinition> = self
            .wiki
            .tools()
            .definitions(&policy)
            .into_iter()
            .map(|tool| ToolDefinition {
                name: tool.name,
                description: tool.description,
                parameters: tool.parameters,
            })
            .collect();
        if allow_write {
            let mut add_sources = add_to_sources_tool_definition();
            sanitize_schema_node(&mut add_sources.parameters);
            tools.push(add_sources);
        }
        tools
    }

    fn is_tool_allowed(&self, ctx: &KnowledgeToolContext, name: &str) -> bool {
        self.list_tools(ctx).iter().any(|tool| tool.name == name)
    }

    pub(crate) async fn call_tool(
        &self,
        ctx: &KnowledgeToolContext,
        name: &str,
        mut arguments: Value,
    ) -> Result<Value, KnowledgeToolError> {
        if !self.is_tool_allowed(ctx, name) {
            return Err(KnowledgeToolError::Denied);
        }
        if ctx.cancellation.is_cancelled() {
            return Err(KnowledgeToolError::Cancelled);
        }
        if Instant::now() >= ctx.deadline {
            return Err(KnowledgeToolError::Timeout);
        }
        let _write_guard = if self.effective_write_allowed(ctx) && tool_changes_vault(name, &arguments) {
            Some(tokio::select! {
                _ = ctx.cancellation.cancelled() => return Err(KnowledgeToolError::Cancelled),
                _ = tokio::time::sleep_until(ctx.deadline) => return Err(KnowledgeToolError::Timeout),
                guard = self.write_gate.writer() => guard,
            })
        } else {
            None
        };
        if !arguments.is_object() {
            return Err(KnowledgeToolError::InvalidArguments(
                "tool arguments must be a JSON object".into(),
            ));
        }

        if name == "wiki_tree"
            && let Some(obj) = arguments.as_object_mut()
            && let Some(sub) = obj.get("sub_path").and_then(Value::as_str)
        {
            let trimmed = sub.trim().trim_matches('/');
            if trimmed.is_empty() || trimmed == "." {
                obj.remove("sub_path");
            }
        }
        normalize_wiki_tool_arguments(name, &mut arguments);

        let max_chars = self
            .settings
            .read()
            .expect("settings lock")
            .max_result_chars
            .clamp(*RESULT_CHARS_RANGE.start(), *RESULT_CHARS_RANGE.end());
        if name == "add_to_sources" {
            let wiki = self.wiki.clone();
            let notify = self.autoflow_notify.clone();
            let raw = tokio::task::spawn_blocking(move || {
                execute_add_to_sources(&wiki, notify.as_ref(), arguments)
            })
            .await
            .map_err(|_| KnowledgeToolError::Unavailable)??;
            return Ok(bound_result_chars(raw, max_chars));
        }
        let write_allowed = self.effective_write_allowed(ctx);
        let cancel = ctx.cancellation.child_token();
        let call_ctx = ToolCallCtx {
            access: if write_allowed {
                ToolAccess::ReadWrite
            } else {
                ToolAccess::ReadOnly
            },
            cancel: cancel.clone(),
            budget: ReadBudget::default(),
        };
        let tools = self.wiki.tools().with_policy(self.tool_policy(write_allowed));
        let outcome = tokio::time::timeout_at(ctx.deadline, tools.call(&call_ctx, name, arguments))
            .await;
        let result = match outcome {
            Ok(result) => result.map_err(map_tool_error)?,
            Err(_) => {
                cancel.cancel();
                return Err(KnowledgeToolError::Timeout);
            }
        };
        Ok(bound_result_chars(result.to_value(), max_chars))
    }
}

/// Whether this call changes the vault and so waits for the write gate.
fn tool_changes_vault(name: &str, arguments: &Value) -> bool {
    let mode = arguments.get("mode").and_then(Value::as_str);
    match name {
        "wiki_log" => mode.is_some_and(|mode| mode.eq_ignore_ascii_case("append")),
        "wiki_schema" => mode.is_some_and(|mode| mode.eq_ignore_ascii_case("write")),
        other => !wiki::is_read_only(other),
    }
}

fn map_tool_error(error: ToolError) -> KnowledgeToolError {
    match error {
        ToolError::Denied => KnowledgeToolError::Denied,
        ToolError::InvalidArguments(message) => KnowledgeToolError::InvalidArguments(message),
        ToolError::ExecutionFailed(message) => KnowledgeToolError::ExecutionFailed(message),
        ToolError::Unavailable => KnowledgeToolError::Unavailable,
        ToolError::Cancelled => KnowledgeToolError::Cancelled,
        ToolError::Timeout => KnowledgeToolError::Timeout,
        ToolError::ReadOnly => KnowledgeToolError::ReadOnly,
    }
}
