use crate::error::{ConfigReason, OrchestratorError};
use crate::{ArtifactInput, ArtifactRef};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// Tên tool dành riêng cho built-in; host không được đăng ký trùng.
pub(crate) const RESERVED_TOOL_NAMES: &[&str] = &["subagent", "skill", "artifact_read"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolEffect {
    ReadOnly,
    Mutating,
    Resumable,
}

/// Tool `Resumable` trả mã này khi operation còn mở gặp lỗi tạm thời: invocation không settle,
/// run chuyển `waiting_retry` và attempt sau gọi lại tool với cùng `invocation_id`.
pub const CODE_TOOL_RETRY_LATER: &str = "TOOL_RETRY_LATER";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolOperationStatus {
    Submitting,
    Running,
    Downloading,
    Committed,
    Cancelled,
    Failed,
    Expired,
}

impl ToolOperationStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Submitting => "submitting",
            Self::Running => "running",
            Self::Downloading => "downloading",
            Self::Committed => "committed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
            Self::Expired => "expired",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "submitting" => Some(Self::Submitting),
            "running" => Some(Self::Running),
            "downloading" => Some(Self::Downloading),
            "committed" => Some(Self::Committed),
            "cancelled" => Some(Self::Cancelled),
            "failed" => Some(Self::Failed),
            "expired" => Some(Self::Expired),
            _ => None,
        }
    }

    pub fn is_open(self) -> bool {
        matches!(self, Self::Submitting | Self::Running | Self::Downloading)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolOperation {
    pub id: String,
    pub invocation_id: String,
    pub provider_ref: Option<String>,
    pub account_key: Option<String>,
    pub remote_session_id: Option<String>,
    pub continuation_key: Option<String>,
    pub batch_index: u32,
    pub repairs_used: u32,
    pub batch_paths_json: Option<String>,
    pub user_turns_before: Option<u32>,
    pub request_json: Option<String>,
    pub status: ToolOperationStatus,
    pub artifact_ids_json: Option<String>,
    pub result_json: Option<String>,
    pub remote_deleted_at: Option<i64>,
    pub last_activity_at: i64,
    pub deadline_at: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OperationUpdate {
    pub status: Option<ToolOperationStatus>,
    pub provider_ref: Option<String>,
    pub account_key: Option<String>,
    pub remote_session_id: Option<String>,
    pub continuation_key: Option<String>,
    pub batch_index: Option<u32>,
    pub repairs_used: Option<u32>,
    pub batch_paths_json: Option<String>,
    pub user_turns_before: Option<u32>,
    pub request_json: Option<String>,
    pub artifact_ids_json: Option<String>,
    pub result_json: Option<String>,
    pub remote_deleted_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolOperationSummary {
    pub operation: ToolOperation,
    pub invocation_status: String,
    pub root_session_id: String,
    pub root_has_active_work: bool,
}

#[derive(Debug, Clone)]
pub struct ToolDescriptor {
    pub name: String,
    pub description: String,
    /// JSON Schema (object) cho arguments.
    pub input_schema: serde_json::Value,
    pub effect: ToolEffect,
}

/// Identity + effective permission snapshot do runtime mint (không lấy từ LLM). Host chỉ
/// đọc; `non_exhaustive` để host không tự dựng scope giả.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ToolScope {
    pub owner_id: String,
    pub workspace_id: String,
    pub session_id: String,
    /// Root của session family (chính `session_id` nếu là Root); engine resolve từ ancestry.
    pub root_session_id: String,
    pub turn_id: String,
    pub run_id: String,
    pub agent_id: String,
    /// Internal `tool_invocations.id`, khác provider `tool_call_id`.
    pub invocation_id: String,
    pub tool_call_id: String,
    /// Effective tools của session (agent ∩ session policy), đã sắp xếp.
    pub allowed_tools: Vec<String>,
    /// Effective skills của session (agent ∩ session policy), đã sắp xếp.
    pub allowed_skills: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CancelReason {
    User,
    Shutdown,
}

/// Token của worker là con của token shutdown, nên đọc token shutdown trước để biết lý do.
#[derive(Debug, Clone)]
pub struct CancelSignal {
    token: CancellationToken,
    shutdown: CancellationToken,
}

impl CancelSignal {
    pub fn new(token: CancellationToken, shutdown: CancellationToken) -> Self {
        Self { token, shutdown }
    }

    pub fn token(&self) -> &CancellationToken {
        &self.token
    }

    pub fn reason(&self) -> Option<CancelReason> {
        if self.shutdown.is_cancelled() {
            Some(CancelReason::Shutdown)
        } else if self.token.is_cancelled() {
            Some(CancelReason::User)
        } else {
            None
        }
    }
}

impl Default for CancelSignal {
    fn default() -> Self {
        Self::new(CancellationToken::new(), CancellationToken::new())
    }
}

#[derive(Debug, Clone)]
pub struct ToolOutcome {
    pub call_id: String,
    pub content: String,
    pub metadata: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolError {
    pub code: String,
    pub message: String,
}

pub(crate) fn valid_tool_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase())
        && name.len() <= 64
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Invocation scope and cooperative cancellation supplied by the runtime.
#[derive(Clone)]
pub struct ToolContext {
    pub(crate) scope: ToolScope,
    pub(crate) cancel: CancelSignal,
    pub(crate) artifacts: Arc<dyn ToolArtifacts>,
    pub(crate) checkpoint: Arc<dyn ToolCheckpoint>,
    pub(crate) operation: Arc<dyn ToolOperationHandle>,
    pub(crate) progress: Option<Arc<dyn Fn(&str, Option<u8>) + Send + Sync>>,
}

impl ToolContext {
    pub fn artifacts(&self) -> &dyn ToolArtifacts {
        self.artifacts.as_ref()
    }
    pub fn checkpoint(&self) -> &dyn ToolCheckpoint {
        self.checkpoint.as_ref()
    }
    pub fn operation(&self) -> &dyn ToolOperationHandle {
        self.operation.as_ref()
    }
    pub fn progress(&self, update: &str) {
        self.report(update, None);
    }
    pub fn progress_with_percent(&self, update: &str, percent: u8) {
        self.report(update, Some(percent.min(100)));
    }
    fn report(&self, update: &str, percent: Option<u8>) {
        let mut end = update.len().min(1024);
        while !update.is_char_boundary(end) {
            end -= 1;
        }
        if let Some(sink) = &self.progress {
            sink(&update[..end], percent);
        }
    }
    pub fn scope(&self) -> &ToolScope {
        &self.scope
    }
    pub fn cancel_signal(&self) -> &CancelSignal {
        &self.cancel
    }
    pub fn cancel_token(&self) -> &CancellationToken {
        self.cancel.token()
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancel.token().is_cancelled()
    }
    pub fn cancel_reason(&self) -> Option<CancelReason> {
        self.cancel.reason()
    }
}

/// A host-provided tool invoked with a runtime-minted scope and cancellation signal.
#[async_trait::async_trait]
pub trait HostTool: Send + Sync {
    fn descriptor(&self) -> ToolDescriptor;
    fn timeout(&self) -> Option<std::time::Duration> {
        None
    }
    async fn execute(
        &self,
        context: ToolContext,
        args: serde_json::Value,
    ) -> Result<ToolOutcome, ToolError>;
}

/// Scoped artifact access for the current invocation.
#[async_trait::async_trait]
pub trait ToolArtifacts: Send + Sync {
    async fn put(&self, input: ArtifactInput) -> Result<ArtifactRef, ToolError>;
    async fn open(&self, artifact_id: &str) -> Result<Box<dyn ArtifactReader>, ToolError>;
}

/// Streams a verified artifact without exposing its local path.
#[async_trait::async_trait]
pub trait ArtifactReader: Send {
    fn metadata(&self) -> &ArtifactRef;
    async fn read_chunk(&mut self, max_chunk: usize) -> Result<Option<Vec<u8>>, ToolError>;
    /// Reads to the end (integrity is verified at EOF).
    async fn read_all(&mut self) -> Result<Vec<u8>, ToolError> {
        let mut bytes = Vec::new();
        while let Some(chunk) = self.read_chunk(64 * 1024).await? {
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }
}

/// Scoped durable checkpoint with compare-and-swap updates.
#[async_trait::async_trait]
pub trait ToolCheckpoint: Send + Sync {
    async fn current(&self) -> Result<Option<String>, ToolError>;
    async fn commit(
        &self,
        manifest_id: &str,
        expected_previous_id: Option<&str>,
    ) -> Result<(), ToolError>;
}

/// Scoped durable operation belonging to the current invocation.
#[async_trait::async_trait]
pub trait ToolOperationHandle: Send + Sync {
    fn is_available(&self) -> bool;
    fn now_secs(&self) -> i64;
    async fn current(&self) -> Result<Option<ToolOperation>, ToolError>;
    async fn begin(&self, deadline_at: i64, provider_ref: &str)
    -> Result<ToolOperation, ToolError>;
    async fn advance(&self, update: OperationUpdate) -> Result<(), ToolError>;
}

mod validate;
pub(crate) use validate::validate_descriptor;

mod services;
