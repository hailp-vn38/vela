//! Public value types của command/read interface (docs/18 §18.4.2).

use crate::tool::ToolOutcome;

/// Principal đã được host xác thực. Không bao giờ deserialize từ input của LLM/client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallerContext {
    pub owner_id: String,
    pub workspace_id: String,
}

impl CallerContext {
    pub fn new(owner_id: impl Into<String>, workspace_id: impl Into<String>) -> Self {
        Self {
            owner_id: owner_id.into(),
            workspace_id: workspace_id.into(),
        }
    }
}

/// Input + run claim đã commit bền vững. Không có nghĩa LLM đã bắt đầu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcceptedTurn {
    pub session_id: String,
    pub turn_id: String,
}

/// Mã lỗi khi run kết thúc do chạm trần ngân sách (`RunBudget`).
pub const CODE_BUDGET_EXHAUSTED: &str = "BUDGET_EXHAUSTED";

/// Mã trên run `completed` khi turn dừng vì chạm `steps` của agent: có bản tóm tắt tiến độ, nhưng
/// việc chưa chắc đã xong (cùng ngữ nghĩa dừng có kiểm soát với [`CODE_BUDGET_EXHAUSTED`]).
pub const CODE_STEP_LIMIT_REACHED: &str = "STEP_LIMIT_REACHED";

/// Ngân sách thực thi của một turn, được lưu bền vững trong `agent_runs.budget_json`
/// và truyền từ Root xuống Child (trừ phần dự trữ `reserve_secs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunBudget {
    /// Thời điểm bắt đầu turn (unix epoch seconds); không đổi qua các attempt.
    pub started_at: i64,
    /// Hạn chót tổng tính cả thời gian chờ (unix epoch seconds).
    pub total_deadline_at: i64,
    /// Giới hạn thời gian thực chạy (seconds).
    pub active_limit_secs: u64,
    /// Phần dự trữ (seconds) để agent tổng hợp kết quả từng phần và để cha kết thúc sau con.
    pub reserve_secs: u64,
    /// Giới hạn tổng token trên cả turn (tùy chọn).
    pub max_tokens: Option<u64>,
    /// Tổng thời gian con đã chờ ở trạng thái `waiting_retry`/`waiting_user`, trừ khỏi thời gian chạy của cha.
    pub waited_secs: u64,
}

/// Tùy chọn bổ sung khi submit một turn mới.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubmitOptions {
    pub budget: Option<RunBudget>,
}

/// Operator đã được host xác thực **và** cấp capability resolve outcome. Không bao giờ deserialize
/// từ input của LLM/client: host mint sau khi kiểm tra AuthN/AuthZ; engine kiểm tra lại
/// owner/workspace và capability trước khi chấp nhận [`VerifiedToolResolution`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct OperatorContext {
    /// Danh tính ghi vào audit (không secret).
    pub operator_id: String,
    pub owner_id: String,
    pub workspace_id: String,
    /// Capability xác minh (resolve) tool outcome không xác định. Mặc định `false`.
    pub can_resolve_interrupted: bool,
}

impl OperatorContext {
    /// Operator **chưa** có capability; gọi [`Self::with_resolve_capability`] sau khi host
    /// đã xác minh quyền.
    pub fn new(
        operator_id: impl Into<String>,
        owner_id: impl Into<String>,
        workspace_id: impl Into<String>,
    ) -> Self {
        Self {
            operator_id: operator_id.into(),
            owner_id: owner_id.into(),
            workspace_id: workspace_id.into(),
            can_resolve_interrupted: false,
        }
    }

    pub fn with_resolve_capability(mut self) -> Self {
        self.can_resolve_interrupted = true;
        self
    }
}

/// Kết luận resolve do operator xác minh bằng hệ thống nguồn (không phải suy đoán của model).
#[derive(Debug, Clone)]
pub enum VerifiedToolResolution {
    /// Tool đã hoàn tất: `outcome` thành tool-result (bounded như outcome thường).
    /// `outcome.call_id` phải là provider call ID của chính invocation.
    ConfirmedCompleted {
        outcome: ToolOutcome,
        evidence: String,
    },
    /// Tool không tạo effect: invocation thành technical failure, **không** auto replay.
    ConfirmedNoEffect { evidence: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RunStatus {
    Running,
    WaitingRetry,
    WaitingUser,
    Completed,
    Failed,
    Cancelled,
    TimedOut,
    Interrupted,
}

impl RunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::WaitingRetry => "waiting_retry",
            Self::WaitingUser => "waiting_user",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::TimedOut => "timed_out",
            Self::Interrupted => "interrupted",
        }
    }

    pub(crate) fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "running" => Self::Running,
            "waiting_retry" => Self::WaitingRetry,
            "waiting_user" => Self::WaitingUser,
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            "timed_out" => Self::TimedOut,
            "interrupted" => Self::Interrupted,
            _ => return None,
        })
    }

    pub fn is_terminal(self) -> bool {
        !matches!(self, Self::Running | Self::WaitingRetry | Self::WaitingUser)
    }

    pub fn is_waiting(self) -> bool {
        matches!(self, Self::WaitingRetry | Self::WaitingUser)
    }
}

/// Lỗi kỹ thuật của run, đã sanitize (không chứa body/secret của provider).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultError {
    pub code: String,
    pub message: String,
}

/// Vai trò hiển thị/liệt kê của artifact (docs/17 §17.2–17.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ArtifactRole {
    Primary,
    Intermediate,
}

impl ArtifactRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Intermediate => "intermediate",
        }
    }

    pub(crate) fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "primary" => Self::Primary,
            "intermediate" => Self::Intermediate,
            _ => return None,
        })
    }
}

/// Tham chiếu bất biến, đã xác minh tới một artifact đã commit (docs/17 §17.2–17.3).
/// Không bao giờ chứa payload byte hay đường dẫn filesystem nội bộ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactRef {
    pub id: String,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub role: ArtifactRole,
}

/// Metadata đầy đủ của một artifact đã commit trong phạm vi một session family (Root + Child),
/// kèm thông tin phiên/agent/tool đã xuất bản artifact đó.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FamilyArtifact {
    pub artifact: ArtifactRef,
    pub root_session_id: String,
    pub producer_session_id: String,
    pub producer_agent_id: String,
    pub turn_id: String,
    pub producer_invocation_id: Option<String>,
    pub producer_tool_name: Option<String>,
    /// Thời điểm tạo (unix epoch seconds).
    pub created_at: i64,
}

/// Lý do và lịch chờ của một run con cháu trong khi root vẫn `running`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingDescendant {
    pub session_id: String,
    pub retry_reason: Option<String>,
    pub next_attempt_at: Option<i64>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
}

/// Read projection của attempt mới nhất cho `(session_id, turn_id)`. `Completed` chỉ là
/// trạng thái thực thi, không khẳng định yêu cầu nghiệp vụ đã đạt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentResult {
    pub session_id: String,
    pub turn_id: String,
    pub run_id: String,
    /// `resume_attempt` của run mới nhất.
    pub attempt: u32,
    pub status: RunStatus,
    /// Số LLM step đã commit của attempt này.
    pub steps: u32,
    /// Tổng input token đã dùng của attempt này.
    pub input_tokens: u64,
    /// Tổng output token đã dùng của attempt này.
    pub output_tokens: u64,
    /// Chỉ có khi attempt mới nhất đã commit `final_message_id`; không lấy assistant
    /// text cuối của session hay của attempt trước.
    pub output: Option<String>,
    /// Văn bản assistant đã commit gần nhất trong cùng `(session_id, turn_id)` khi chưa có `output`.
    pub partial_output: Option<String>,
    pub final_message_id: Option<String>,
    pub error: Option<ResultError>,
    pub next_attempt_at: Option<i64>,
    pub retry_reason: Option<String>,
    /// Trang đầu giới hạn các artifact đã commit của turn (docs/18 §18.7).
    pub artifact_preview: Vec<ArtifactRef>,
    /// Cursor opaque để đọc trang artifact tiếp theo qua `Orchestrator::list_artifacts`.
    pub artifacts_next_cursor: Option<String>,
}

impl AgentResult {
    /// Tổng token (`input_tokens + output_tokens`) đã ghi nhận cho attempt này.
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens.saturating_add(self.output_tokens)
    }
}
