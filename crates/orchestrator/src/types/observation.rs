use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MessageRole {
    User,
    Assistant,
    Tool,
}

impl MessageRole {
    pub(crate) fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "user" => Self::User,
            "assistant" => Self::Assistant,
            "tool" => Self::Tool,
            _ => return None,
        })
    }
}

/// Canonical message đã authorize/redact của một session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageView {
    pub id: String,
    pub sequence: u64,
    pub role: MessageRole,
    pub text: String,
    /// Attempt tạo ra message (assistant/tool); `None` với input của user.
    pub run_id: Option<String>,
    /// Provider call ID của tool-result message; `None` với role khác.
    pub tool_call_id: Option<String>,
    /// Tool calls mà assistant message này yêu cầu (rỗng nếu là câu trả lời cuối).
    pub tool_calls: Vec<MessageToolCall>,
}

/// Tool call đã persist trong một assistant message (kèm `arguments` JSON).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageToolCall {
    /// Provider call ID, chỉ duy nhất trong assistant message chứa nó.
    pub call_id: String,
    pub name: String,
    /// Tham số JSON mà model truyền khi gọi tool.
    pub arguments: serde_json::Value,
}

/// Thu hẹp quyền của **một** session so với `AgentDefinition`. `None` = kế thừa agent;
/// `Some(list)` = chỉ giữ phần giao với quyền của agent. Policy không bao giờ mở rộng quyền.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionPolicy {
    pub allowed_tools: Option<Vec<String>>,
    pub allowed_skills: Option<Vec<String>>,
    /// Trần quyền cho child do session này tạo: quyền của child là
    /// `AgentDefinition(child) ∩ trần`. `None` = child dùng đủ quyền của định nghĩa agent
    /// (do host duyệt lúc cấu hình). `allowed_tools`/`allowed_skills` ở trên chỉ áp cho chính
    /// session này, không tự áp xuống child.
    pub child_allowed_tools: Option<Vec<String>>,
    pub child_allowed_skills: Option<Vec<String>>,
}

impl SessionPolicy {
    pub fn with_allowed_tools<I, S>(mut self, tools: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.allowed_tools = Some(tools.into_iter().map(Into::into).collect());
        self
    }

    pub fn with_allowed_skills<I, S>(mut self, skills: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.allowed_skills = Some(skills.into_iter().map(Into::into).collect());
        self
    }

    /// Trần tool cho mọi child do session này tạo (xem [`SessionPolicy::child_allowed_tools`]).
    pub fn with_child_allowed_tools<I, S>(mut self, tools: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.child_allowed_tools = Some(tools.into_iter().map(Into::into).collect());
        self
    }

    /// Trần skill cho mọi child do session này tạo.
    pub fn with_child_allowed_skills<I, S>(mut self, skills: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.child_allowed_skills = Some(skills.into_iter().map(Into::into).collect());
        self
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageRequest {
    /// Cursor opaque từ trang trước; gắn với đúng session, không phải authorization token.
    pub cursor: Option<String>,
    /// Được engine clamp vào `1..=page_size`.
    pub limit: u32,
}

impl PageRequest {
    pub fn first(limit: u32) -> Self {
        Self {
            cursor: None,
            limit,
        }
    }

    pub fn after(cursor: impl Into<String>, limit: u32) -> Self {
        Self {
            cursor: Some(cursor.into()),
            limit,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<String>,
}

/// Trạng thái của một tool invocation trong snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum InvocationStatus {
    Requested,
    Running,
    Completed,
    Failed,
    Cancelled,
    /// Outcome không xác định: cần operator resolve, không bao giờ tự replay (nếu không replay-safe).
    Interrupted,
}

impl InvocationStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Requested => "requested",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Interrupted => "interrupted",
        }
    }

    pub(crate) fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "requested" => Self::Requested,
            "running" => Self::Running,
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            "interrupted" => Self::Interrupted,
            _ => return None,
        })
    }
}

/// Attempt (run) trong snapshot; số liệu là snapshot tổng, không phải timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSnapshot {
    pub run_id: String,
    pub turn_id: String,
    /// `resume_attempt` của run.
    pub attempt: u32,
    pub status: RunStatus,
    pub steps: u32,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub error: Option<ResultError>,
    pub next_attempt_at: Option<i64>,
    pub retry_reason: Option<String>,
}

impl RunSnapshot {
    /// Tổng token (`input_tokens + output_tokens`) đã ghi nhận cho attempt này.
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens.saturating_add(self.output_tokens)
    }
}

/// Tool invocation trong snapshot (kèm `arguments` và `result` đã persist cho UI/observability).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvocationSnapshot {
    /// Internal invocation ID (dùng cho `resolve_interrupted_invocation`).
    pub invocation_id: String,
    pub run_id: String,
    /// Provider call ID.
    pub tool_call_id: String,
    pub tool_name: String,
    /// Tham số JSON đã persist của invocation.
    pub arguments: serde_json::Value,
    pub status: InvocationStatus,
    /// Kết quả JSON đã persist (`{"content", "metadata"}` hoặc `{"error"}`); `None` khi chưa settle.
    pub result: Option<serde_json::Value>,
    /// Child session do invocation `subagent` tạo.
    pub child_session_id: Option<String>,
    pub error_code: Option<String>,
}

/// Trạng thái canonical của một session trong family, đọc cùng một read transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSnapshot {
    pub session_id: String,
    /// `None` với Root.
    pub parent_session_id: Option<String>,
    pub agent_id: String,
    pub archived: bool,
    /// Revision đã commit của session này; không phải cursor replay.
    pub state_revision: i64,
    /// Attempt mới nhất của session (đang `Running` nếu session đang active).
    pub latest_run: Option<RunSnapshot>,
    /// Message gần nhất (≤ `page_size`) theo `sequence` tăng dần; lịch sử dài đọc bằng `history`.
    pub recent_messages: Vec<MessageView>,
    /// Invocation gần nhất (≤ `page_size`) theo thứ tự tạo.
    pub invocations: Vec<InvocationSnapshot>,
}

/// Snapshot nhất quán của Root và các Child đã xác nhận trong SQLite (docs/16 §16.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FamilySnapshot {
    pub root: SessionSnapshot,
    /// Child theo thứ tự tạo (bị chặn ở một trần cố định; xem `children_truncated`).
    pub children: Vec<SessionSnapshot>,
    pub children_truncated: bool,
}

impl FamilySnapshot {
    /// Còn run chưa terminal (`Running | WaitingRetry | WaitingUser`) trong family: host phải
    /// refresh snapshot định kỳ để bắt terminal commit hoặc tiến trình retry.
    pub fn has_active_work(&self) -> bool {
        self.sessions()
            .any(|s| matches!(&s.latest_run, Some(r) if !r.status.is_terminal()))
    }

    /// Root rồi tới các Child.
    pub fn sessions(&self) -> impl Iterator<Item = &SessionSnapshot> {
        std::iter::once(&self.root).chain(self.children.iter())
    }

    pub fn session(&self, session_id: &str) -> Option<&SessionSnapshot> {
        self.sessions().find(|s| s.session_id == session_id)
    }

    /// `true` nếu snapshot này phản ánh ít nhất `revision` của `session_id`. Session chưa có
    /// trong snapshot (child mới) thì chưa đủ mới.
    pub fn covers(&self, session_id: &str, revision: i64) -> bool {
        self.session(session_id)
            .is_some_and(|s| s.state_revision >= revision)
    }
}
