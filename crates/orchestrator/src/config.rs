use crate::error::{ConfigReason, OrchestratorError};
use std::time::Duration;

/// Giới hạn vận hành của managed execution (đơn vị trong tên field).
#[derive(Debug, Clone)]
pub struct RuntimeConfig {
    /// Chu kỳ sweep của supervisor: reconcile durable claim chưa có owner trong process.
    pub supervisor_sweep: Duration,
    /// Trần số item mỗi trang history; `limit` của host được clamp vào `1..=page_size`.
    pub page_size: u32,
    /// Thời gian chờ các local task quiesce/join **sau khi** đã yêu cầu cancel hợp tác trong
    /// `shutdown()`. Hết hạn mà còn task có thể ghi: `shutdown` trả lỗi và giữ owner lock.
    pub shutdown_grace: Duration,
    /// Thời gian drain trước khi cancel: admission mới đã bị từ chối, run đang chạy được tự
    /// kết thúc. `0` = cancel hợp tác ngay (mặc định).
    pub shutdown_drain: Duration,
    /// Số attempt liên tiếp không tạo được step mới được phép resume tự động trong một turn; có
    /// step mới thì đếm lại từ đầu, nên turn dài được chặn bởi ngân sách chứ không bởi số lỗi rải
    /// rác. Vượt thì attempt cuối giữ `interrupted` với `RECOVERY_ATTEMPTS_EXHAUSTED`.
    pub max_resume_attempts: u32,
    /// Timeout của *một* thao tác tool (không phải của cả run). Quá hạn: tool ReadOnly trả
    /// lỗi kỹ thuật `TOOL_TIMEOUT`; tool Mutating có outcome unknown → run `interrupted`.
    pub tool_timeout: Duration,
    /// Trần byte model-visible của một tool result; vượt thì cắt kèm marker rõ ràng.
    pub tool_output_cap_bytes: usize,
    /// Trần byte được persist trong `result_json`; vượt thì outcome bị từ chối bằng
    /// `TOOL_OUTPUT_TOO_LARGE` (không persist phần dư).
    pub tool_result_hard_cap_bytes: usize,
    /// Trần byte của một `SKILL.md`; vượt thì `skill(id)` trả lỗi rõ, không cắt âm thầm.
    pub skill_max_bytes: usize,
    /// Context window (token, **ước lượng** ~4 byte/token) dùng để quyết định compaction.
    pub context_limit_tokens: usize,
    /// Phần trăm `context_limit_tokens` mà request ước lượng chạm tới thì auto compaction.
    pub compaction_threshold_percent: u8,
    /// Số exchange settled gần nhất luôn giữ nguyên văn (không đưa vào summary).
    pub compaction_keep_recent: usize,
    /// Sức chứa của broadcast `ExecutionFeed` (số event). Subscriber chậm hơn mức này nhận
    /// `ResyncRequired`; publisher không bao giờ bị chặn.
    pub event_capacity: usize,
    /// Trần byte của một `text.delta`; fragment lớn hơn được cắt thành nhiều delta liên tiếp
    /// (không mất text, giữ thứ tự).
    pub event_delta_max_bytes: usize,
    /// Khoảng tối thiểu giữa hai `tool.progress` của cùng một invocation; update tới sớm hơn bị
    /// bỏ (ephemeral, best-effort).
    pub progress_min_interval: Duration,
    /// Chu kỳ host refresh snapshot khi family còn active, kể cả khi stream còn sống (bắt
    /// terminal commit bị mất publication). Engine không tự refresh: đây là giá trị host đọc
    /// qua `Orchestrator::snapshot_refresh_interval`.
    pub snapshot_refresh: Duration,
    /// Trần byte của một artifact đơn lẻ (`ArtifactStore::put`); vượt thì từ chối ghi.
    pub artifact_max_bytes: u64,
    /// Tổng quota byte tối đa của các artifact đã commit trong một `(owner_id, workspace_id)`.
    pub owner_workspace_quota_bytes: u64,
    /// Dung lượng đĩa trống tối thiểu phải còn lại trên filesystem chứa artifact store.
    pub disk_reserve_bytes: u64,
    /// Trần byte tối đa cho một lần mở/tải artifact (`Orchestrator::open_artifact`).
    pub download_max_bytes: u64,
    /// Số lượng `ArtifactRef` tối đa trả về trực tiếp trong `AgentResult::artifact_preview`
    /// (`1..=page_size`).
    pub artifact_preview_limit: u32,
    /// Thời gian ân hạn trước khi orphan sweep xóa file staging/unpublished chưa có metadata.
    pub artifact_staging_grace: Duration,
    /// Số **root** run được chạy đồng thời; claim vượt mức vẫn durable (`running`) và chờ slot
    /// theo thứ tự admission. Child run không bị tính để parent đang chờ không bao giờ deadlock
    /// (depth 1 + tool tuần tự nên mỗi root có tối đa một child active). `None` = không giới hạn.
    pub max_concurrent_root_runs: Option<usize>,
    /// Trần số ký tự của `Task::output_preview`.
    pub task_output_preview_chars: usize,
}

impl Default for RuntimeConfig {
    /// Giá trị theo profile G0 (estimated, chưa phải số đo).
    fn default() -> Self {
        const MIB: u64 = 1024 * 1024;
        Self {
            supervisor_sweep: Duration::from_secs(30),
            page_size: 50,
            shutdown_grace: Duration::from_secs(30),
            shutdown_drain: Duration::ZERO,
            max_resume_attempts: 10,
            tool_timeout: Duration::from_secs(300),
            tool_output_cap_bytes: 64 * 1024,
            tool_result_hard_cap_bytes: 8 * 1024 * 1024,
            skill_max_bytes: 64 * 1024,
            context_limit_tokens: 100_000,
            compaction_threshold_percent: 80,
            compaction_keep_recent: 2,
            event_capacity: 4096,
            event_delta_max_bytes: 4 * 1024,
            progress_min_interval: Duration::from_millis(200),
            snapshot_refresh: Duration::from_secs(30),
            artifact_max_bytes: 128 * MIB,
            owner_workspace_quota_bytes: 4 * 1024 * MIB,
            disk_reserve_bytes: 1024 * MIB,
            download_max_bytes: 256 * MIB,
            artifact_preview_limit: 20,
            artifact_staging_grace: Duration::from_secs(300),
            max_concurrent_root_runs: None,
            task_output_preview_chars: 2000,
        }
    }
}

impl RuntimeConfig {
    pub(crate) fn validate(&self) -> Result<(), OrchestratorError> {
        let bad = |m: &str| {
            Err(OrchestratorError::config(
                ConfigReason::InvalidRuntimeConfig,
                m,
            ))
        };
        if self.supervisor_sweep.is_zero() {
            return bad("supervisor_sweep must be > 0");
        }
        if self.max_concurrent_root_runs == Some(0) {
            return bad("max_concurrent_root_runs must be > 0 when set");
        }
        if self.task_output_preview_chars == 0 {
            return bad("task_output_preview_chars must be > 0");
        }
        if self.shutdown_grace.is_zero() {
            return bad("shutdown_grace must be > 0");
        }
        if !(1..=100).contains(&self.max_resume_attempts) {
            return bad("max_resume_attempts must be in 1..=100");
        }
        if self.tool_timeout.is_zero() {
            return bad("tool_timeout must be > 0");
        }
        if self.tool_output_cap_bytes == 0
            || self.tool_output_cap_bytes > self.tool_result_hard_cap_bytes
        {
            return bad("tool_output_cap_bytes must be in 1..=tool_result_hard_cap_bytes");
        }
        if self.skill_max_bytes == 0 {
            return bad("skill_max_bytes must be > 0");
        }
        if self.context_limit_tokens == 0 {
            return bad("context_limit_tokens must be > 0");
        }
        if !(1..=99).contains(&self.compaction_threshold_percent) {
            return bad("compaction_threshold_percent must be in 1..=99");
        }
        if self.compaction_keep_recent == 0 {
            return bad("compaction_keep_recent must be >= 1");
        }
        if !(1..=500).contains(&self.page_size) {
            return bad("page_size must be in 1..=500");
        }
        if !(2..=65_536).contains(&self.event_capacity) {
            return bad("event_capacity must be in 2..=65536");
        }
        if !(64..=64 * 1024).contains(&self.event_delta_max_bytes) {
            return bad("event_delta_max_bytes must be in 64..=65536");
        }
        if self.snapshot_refresh.is_zero() {
            return bad("snapshot_refresh must be > 0");
        }
        if self.artifact_max_bytes == 0
            || self.artifact_max_bytes > self.owner_workspace_quota_bytes
        {
            return bad("artifact_max_bytes must be in 1..=owner_workspace_quota_bytes");
        }
        if self.download_max_bytes < self.artifact_max_bytes {
            return bad("download_max_bytes must be >= artifact_max_bytes");
        }
        if !(1..=500).contains(&self.artifact_preview_limit) {
            return bad("artifact_preview_limit must be in 1..=500");
        }
        if self.artifact_staging_grace.is_zero() {
            return bad("artifact_staging_grace must be > 0");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequestLimits {
    pub first_byte: Duration,
    pub idle: Duration,
    pub max_total: Duration,
    /// Số lần thử lại nhanh trong cùng một bước LLM (mặc định: 2; profile `Agentic`: 1).
    pub fast_retries: u8,
}

impl RequestLimits {
    /// Cả ba giới hạn bằng nhau: giữ hành vi deadline cũ cho test và host chưa chuyển đổi.
    pub const fn uniform(limit: Duration) -> Self {
        Self {
            first_byte: limit,
            idle: limit,
            max_total: limit,
            fast_retries: 2,
        }
    }
}

impl Default for RequestLimits {
    fn default() -> Self {
        Self::uniform(Duration::from_secs(120))
    }
}
