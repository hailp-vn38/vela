use super::settings::{MAX_TOKENS, persist_settings, unix_now};
use super::{
    CALL_TIMEOUT_MS_RANGE, CONCURRENCY_RANGE, KnowledgeMcp, KnowledgeMcpAccess,
    KnowledgeMcpAdminError, KnowledgeMcpShared, KnowledgeMcpTokenEntry, KnowledgeMcpTokenSummary,
    KnowledgeToolContext, RESULT_CHARS_RANGE, UpdateKnowledgeMcpInput, load_or_seed_settings,
};
use crate::{config::WikiMcpConfig, providers::llm::ToolDefinition};
use serde_json::{Value, json};
use std::{ops::Deref, sync::Arc, time::Duration};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use wiki_mcp::Policy as ToolPolicy;

pub(crate) struct KnowledgeMcpAdmin {
    pub(super) shared: Arc<KnowledgeMcpShared>,
}

impl Deref for KnowledgeMcpAdmin {
    type Target = KnowledgeMcpShared;

    fn deref(&self) -> &Self::Target {
        &self.shared
    }
}

impl KnowledgeMcpAdmin {
    pub(crate) fn reload_from_disk(&self, cfg: &WikiMcpConfig) {
        let refreshed = load_or_seed_settings(cfg, self.store_path.as_ref());
        let mut guard = self.settings.write().expect("settings lock");
        *guard = refreshed;
        self.tool_host.update_policy(ToolPolicy {
            allow_write: guard.allow_write,
            max_concurrency: guard.max_concurrency,
            call_timeout: Duration::from_millis(guard.call_timeout_ms),
            max_result_chars: guard.max_result_chars,
        });
    }

    pub(crate) fn admin_snapshot(&self) -> Value {
        let guard = self.settings.read().expect("settings lock").clone();
        let mcp = KnowledgeMcp {
            shared: Arc::clone(&self.shared),
        };
        let read_only_tools = mcp.list_tools(&KnowledgeToolContext {
            access: KnowledgeMcpAccess::ReadOnly,
            cancellation: CancellationToken::new(),
            deadline: Instant::now(),
        });
        let write_tools = mcp.list_tools(&KnowledgeToolContext {
            access: KnowledgeMcpAccess::ReadWrite,
            cancellation: CancellationToken::new(),
            deadline: Instant::now(),
        });
        let ro_names: Vec<&str> = read_only_tools.iter().map(|t| t.name.as_str()).collect();
        let tools_view: Vec<Value> = write_tools
            .iter()
            .map(|t: &ToolDefinition| {
                let is_ro = ro_names.contains(&t.name.as_str());
                json!({ "name": t.name, "description": t.description,
                "access": if is_ro { "read_only" } else { "read_write" } })
            })
            .collect();
        let token_summaries: Vec<KnowledgeMcpTokenSummary> = guard
            .tokens
            .iter()
            .map(KnowledgeMcpTokenEntry::to_summary)
            .collect();
        let wiki_status = self
            .engine
            .status()
            .ok()
            .and_then(|s| serde_json::to_value(s).ok())
            .unwrap_or(Value::Null);
        json!({
            "revision": guard.revision, "enabled": guard.enabled, "path": guard.path,
            "allow_write": guard.allow_write, "max_concurrency": guard.max_concurrency,
            "call_timeout_ms": guard.call_timeout_ms, "max_result_chars": guard.max_result_chars,
            "tokens": token_summaries, "tools": tools_view,
            "read_only_tools_count": read_only_tools.len(),
            "read_write_tools_count": write_tools.len(), "wiki_status": wiki_status,
        })
    }

    pub(crate) fn update_settings(
        &self,
        input: UpdateKnowledgeMcpInput,
        header_revision: Option<i64>,
    ) -> Result<Value, KnowledgeMcpAdminError> {
        let mut guard = self.settings.write().expect("settings lock");
        if let Some(expected_rev) = header_revision.or(input.expected_revision)
            && expected_rev != guard.revision
        {
            return Err(KnowledgeMcpAdminError::RevisionConflict);
        }
        if let Some(mc) = input.max_concurrency {
            if !CONCURRENCY_RANGE.contains(&mc) {
                return Err(KnowledgeMcpAdminError::ValidationFailed);
            }
            guard.max_concurrency = mc;
        }
        if let Some(timeout) = input.call_timeout_ms {
            if !CALL_TIMEOUT_MS_RANGE.contains(&timeout) {
                return Err(KnowledgeMcpAdminError::ValidationFailed);
            }
            guard.call_timeout_ms = timeout;
        }
        if let Some(chars) = input.max_result_chars {
            if !RESULT_CHARS_RANGE.contains(&chars) {
                return Err(KnowledgeMcpAdminError::ValidationFailed);
            }
            guard.max_result_chars = chars;
        }
        guard.enabled = input.enabled;
        guard.allow_write = input.allow_write;
        guard.revision = guard.revision.saturating_add(1);
        persist_settings(self.store_path.as_ref(), &guard);
        self.tool_host.update_policy(ToolPolicy {
            allow_write: guard.allow_write,
            max_concurrency: guard.max_concurrency,
            call_timeout: Duration::from_millis(guard.call_timeout_ms),
            max_result_chars: guard.max_result_chars,
        });
        drop(guard);
        Ok(self.admin_snapshot())
    }

    pub(crate) fn create_token(
        &self,
        name: String,
        access: KnowledgeMcpAccess,
        custom_token: Option<String>,
    ) -> Result<(KnowledgeMcpTokenEntry, Value), KnowledgeMcpAdminError> {
        let clean_name = name.trim();
        if clean_name.is_empty() || clean_name.len() > 128 {
            return Err(KnowledgeMcpAdminError::ValidationFailed);
        }
        let token_str = match custom_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(custom) => {
                if custom.len() < 8 || custom.len() > 512 {
                    return Err(KnowledgeMcpAdminError::ValidationFailed);
                }
                custom.to_owned()
            }
            None => format!(
                "kmcp_{}{}",
                uuid::Uuid::new_v4().simple(),
                uuid::Uuid::new_v4().simple()
            ),
        };
        let entry = KnowledgeMcpTokenEntry {
            id: uuid::Uuid::new_v4().to_string(),
            name: clean_name.to_owned(),
            token: token_str,
            access,
            created_at: unix_now(),
        };
        let mut guard = self.settings.write().expect("settings lock");
        if guard.tokens.len() >= MAX_TOKENS {
            return Err(KnowledgeMcpAdminError::ValidationFailed);
        }
        guard.tokens.push(entry.clone());
        guard.revision = guard.revision.saturating_add(1);
        persist_settings(self.store_path.as_ref(), &guard);
        drop(guard);
        Ok((entry, self.admin_snapshot()))
    }

    pub(crate) fn delete_token(&self, id: &str) -> Result<Value, KnowledgeMcpAdminError> {
        let mut guard = self.settings.write().expect("settings lock");
        let before = guard.tokens.len();
        guard.tokens.retain(|t| t.id != id);
        if guard.tokens.len() == before {
            return Err(KnowledgeMcpAdminError::NotFound);
        }
        guard.revision = guard.revision.saturating_add(1);
        persist_settings(self.store_path.as_ref(), &guard);
        drop(guard);
        Ok(self.admin_snapshot())
    }
}
