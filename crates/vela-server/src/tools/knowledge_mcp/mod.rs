//! Transport-independent Knowledge (LLM Wiki) MCP authority, schema sanitization, runtime settings,
//! token management, and tool dispatch.

mod admin;
mod settings;
mod staging;
#[cfg(test)]
mod tests;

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
use llm_wiki::{AdaptiveReadBudget, WikiEngine, WikiError, is_read_only_wiki_tool};
use serde_json::{Value, json};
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
use wiki_core::Vault;
use wiki_mcp::{
    Access as ToolAccess, CallCtx as ToolCallCtx, Policy as ToolPolicy, ToolError, ToolHost,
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
        Some(ToolFailure {
            source: ToolSource::Knowledge,
            class,
        })
    }
}

impl std::fmt::Display for KnowledgeToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidArguments(message) => write!(f, "invalid_arguments: {message}"),
            Self::ExecutionFailed(message) => write!(
                f,
                "{}: {message}",
                ToolFailure {
                    source: ToolSource::Knowledge,
                    class: FailureClass::Error
                }
                .code()
            ),
            error => f.write_str(
                &error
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
            WikiError::InvalidToolArguments { message, .. } => Self::InvalidArguments(message),
            WikiError::UnknownTool(_) => Self::Denied,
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
    engine: Arc<WikiEngine>,
    tool_host: Arc<ToolHost>,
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
        engine: Arc<WikiEngine>,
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
        let vault = Arc::new(
            Vault::open(wiki_core::VaultConfig::new(&engine.config().data_root))
                .expect("test WikiEngine fixture vault should open"),
        );
        Self::from_config(
            engine,
            vault,
            Arc::new(crate::app::KnowledgeWriteGate::default()),
            autoflow_notify,
            &cfg,
            None,
        )
    }

    pub(crate) fn from_config(
        engine: Arc<WikiEngine>,
        vault: Arc<Vault>,
        write_gate: Arc<crate::app::KnowledgeWriteGate>,
        autoflow_notify: Option<Arc<Notify>>,
        cfg: &WikiMcpConfig,
        store_dir: Option<&Path>,
    ) -> Self {
        Self::from_config_pair(engine, vault, write_gate, autoflow_notify, cfg, store_dir)
            .mcp
            .as_ref()
            .clone()
    }

    pub(crate) fn from_config_pair(
        engine: Arc<WikiEngine>,
        vault: Arc<Vault>,
        write_gate: Arc<crate::app::KnowledgeWriteGate>,
        autoflow_notify: Option<Arc<Notify>>,
        cfg: &WikiMcpConfig,
        store_dir: Option<&Path>,
    ) -> KnowledgeMcpHandles {
        let tool_host = Arc::new(ToolHost::new(
            Arc::clone(&vault),
            ToolPolicy {
                allow_write: cfg.allow_write,
                max_concurrency: cfg.max_concurrency,
                call_timeout: Duration::from_millis(cfg.call_timeout_ms),
                max_result_chars: cfg.max_result_chars,
            },
        ));

        let store_path = store_dir.map(|d| d.join(SETTINGS_FILENAME));
        let settings = load_or_seed_settings(cfg, store_path.as_ref());

        let shared = Arc::new(KnowledgeMcpShared {
            engine,
            tool_host,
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

    pub(crate) fn list_tools(&self, ctx: &KnowledgeToolContext) -> Vec<ToolDefinition> {
        let access = if self.effective_write_allowed(ctx) {
            ToolAccess::ReadWrite
        } else {
            ToolAccess::ReadOnly
        };
        let mut tools: Vec<ToolDefinition> = self
            .tool_host
            .list_tools(access)
            .into_iter()
            .map(|tool| ToolDefinition {
                name: tool.name,
                description: tool.description,
                parameters: tool.parameters,
            })
            .collect();
        if access == ToolAccess::ReadWrite {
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
        let _write_guard = if self.effective_write_allowed(ctx) && !is_read_only_wiki_tool(name) {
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
            let engine = Arc::clone(&self.engine);
            let notify = self.autoflow_notify.clone();
            let raw = tokio::task::spawn_blocking(move || {
                execute_add_to_sources(&engine, notify.as_ref(), arguments)
            })
            .await
            .map_err(|_| KnowledgeToolError::Unavailable)??;
            return Ok(bound_result_chars(raw, max_chars));
        }
        if matches!(name, "wiki_lint" | "wiki_log" | "wiki_schema") {
            return self.call_legacy_tool(ctx, name, arguments, max_chars).await;
        }
        let access = if self.effective_write_allowed(ctx) {
            ToolAccess::ReadWrite
        } else {
            ToolAccess::ReadOnly
        };
        self.tool_host
            .call(
                ToolCallCtx {
                    access,
                    cancel: ctx.cancellation.clone(),
                    deadline: ctx.deadline,
                },
                name,
                arguments,
            )
            .await
            .map_err(map_tool_error)
    }

    async fn call_legacy_tool(
        &self,
        ctx: &KnowledgeToolContext,
        name: &str,
        arguments: Value,
        max_chars: usize,
    ) -> Result<Value, KnowledgeToolError> {
        let engine = Arc::clone(&self.engine);
        let name = name.to_owned();
        let budget = AdaptiveReadBudget {
            default_lines: 160,
            max_window_chars: max_chars.saturating_sub(1024).max(1024),
            compact_index_max_chars: max_chars.saturating_sub(1024).max(1024),
        };
        let mut task = tokio::task::spawn_blocking(move || {
            let outcome = engine.execute_llm_tool_with_budget(&name, arguments, budget)?;
            Ok::<_, KnowledgeToolError>(json!({
                "tool": name,
                "content": outcome.content,
                "metadata": outcome.metadata,
            }))
        });
        let value = tokio::select! {
            biased;
            _ = ctx.cancellation.cancelled() => {
                task.abort();
                return Err(KnowledgeToolError::Cancelled);
            }
            _ = tokio::time::sleep_until(ctx.deadline) => {
                task.abort();
                return Err(KnowledgeToolError::Timeout);
            }
            result = &mut task => result.map_err(|_| KnowledgeToolError::Unavailable)??,
        };
        Ok(bound_result_chars(value, max_chars))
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
