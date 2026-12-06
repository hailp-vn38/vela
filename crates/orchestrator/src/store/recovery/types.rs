use super::*;

pub(super) const CODE_OUTCOME_UNKNOWN: &str = "TOOL_OUTCOME_UNKNOWN";

pub(crate) const CODE_INTERRUPTED: &str = "INTERRUPTED";
pub(crate) const CODE_SHUTTING_DOWN: &str = "SHUTTING_DOWN";
pub(crate) const CODE_CONFIG_CHANGED: &str = "PROVIDER_CONFIG_CHANGED";
pub(crate) const CODE_BLOCKED: &str = "RECOVERY_BLOCKED";
pub(crate) const CODE_EXHAUSTED: &str = "RECOVERY_ATTEMPTS_EXHAUSTED";
pub(crate) const CODE_RETRY_DUE: &str = "RETRY_DUE";
/// Supervisor bỏ cuộc sau nhiều lần liên tiếp không commit được (store ghi lỗi kéo dài).
/// Phục hồi được ở lần khởi động sau, theo đúng điều kiện an toàn như mọi attempt khác.
pub(crate) const CODE_STORE_UNAVAILABLE: &str = "STORE_UNAVAILABLE";
/// Child turn không được resume vì tool call `subagent` của parent đã có kết quả (parent đã
/// nhận lỗi và đi tiếp): không ai tiêu thụ output nữa. Không chặn admission của child session.
pub(crate) const CODE_DELEGATION_CLOSED: &str = "DELEGATION_CLOSED";
/// Operator xác nhận tool không tạo side effect: invocation thành technical failure.
pub(crate) const CODE_NO_EFFECT: &str = "TOOL_NO_EFFECT_CONFIRMED";

/// `error_code` của một attempt `interrupted` mà startup/operator/supervisor được phép thử phục hồi.
/// `RECOVERY_ATTEMPTS_EXHAUSTED` cố ý không có ở đây: cần người xử lý, không vòng lặp vô hạn.
const RECOVERABLE_CODES: &str = "'INTERRUPTED','SHUTTING_DOWN','TOOL_OUTCOME_UNKNOWN',\
                                 'PROVIDER_CONFIG_CHANGED','RECOVERY_BLOCKED','STORE_UNAVAILABLE',\
                                 'RETRY_DUE'";

/// Điều kiện của attempt đáng được phục hồi (tham số `r` là alias của `agent_runs`): attempt
/// mới nhất của turn mới nhất trong session, đã `interrupted` vì lý do phục hồi được, và
/// session không còn run active (`running`, `waiting_retry`, `waiting_user`).
pub(in crate::store) fn candidate_filter() -> String {
    format!(
        "r.status = 'interrupted' AND r.error_code IN ({RECOVERABLE_CODES}) \
         AND r.resume_attempt = (SELECT MAX(x.resume_attempt) FROM agent_runs x \
              WHERE x.session_id = r.session_id AND x.turn_id = r.turn_id) \
         AND NOT EXISTS (SELECT 1 FROM agent_runs z WHERE z.session_id = r.session_id \
              AND z.turn_id <> r.turn_id AND z.rowid > r.rowid) \
         AND NOT EXISTS (SELECT 1 FROM agent_runs y WHERE y.session_id = r.session_id \
              AND y.status IN ('running', 'waiting_retry', 'waiting_user'))"
    )
}

/// Chính sách recovery do engine cung cấp (store không biết registry/tool).
pub(crate) struct RecoveryPolicy<'a> {
    /// Trần `resume_attempt` được phép tạo (attempt đầu tiên là 0).
    pub max_resume_attempt: u32,
    /// Routing hiện hành của agent; `None` nếu agent không còn được cấu hình.
    pub route: &'a (dyn Fn(&str) -> Option<RunRoute> + Sync),
    /// Tool có thể chạy lại an toàn dù outcome lần trước không xác định (skill, subagent đã
    /// idempotent theo invocation ID, tool ReadOnly). Tool không rõ → `false`.
    pub replay_safe: &'a (dyn Fn(&str) -> bool + Sync),
}

/// Kết luận phục hồi của một attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TurnRecovery {
    /// Đã tạo attempt mới (`running`) giữ nguyên `turn_id`.
    Resumed,
    /// Bị chặn: giữ `interrupted` với mã này; session/result phản ánh đúng trạng thái.
    Blocked(&'static str),
    /// Hết `resume_attempt`: cần người xử lý.
    Exhausted,
    /// Không còn điều kiện phục hồi (đã xử lý, session bận, turn đã cũ…).
    NotApplicable,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RecoveryReport {
    pub resumed: u32,
    pub blocked: u32,
    pub exhausted: u32,
}

/// Quyết định của operator đã được chuẩn hóa để store ghi trong một transaction.
pub(crate) struct Resolution {
    pub operator_id: String,
    pub evidence: String,
    /// Provider call ID mà operator tuyên bố outcome thuộc về (nếu có) — phải khớp invocation.
    pub outcome_call_id: Option<String>,
    pub settled: Settled,
}

pub(super) struct Unsettled {
    pub(super) tool_name: String,
    pub(super) status: String,
    pub(super) child_session_id: Option<String>,
    pub(super) child_turn_id: Option<String>,
}
