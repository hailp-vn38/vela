//! `SkillManager` (docs/04, ADR-019): index bất biến từ `skills/<id>/SKILL.md` với hỗ trợ
//! hot-reload nguyên tử (`Orchestrator::reload_skills`) và snapshot `Arc<SkillManager>` theo từng run.
//!
//! - Mỗi `AgentRun` ghim một `Arc<SkillManager>` cố định lúc bắt đầu; `reload_skills()` cập nhật
//!   snapshot cho các lượt chạy mới mà không cần khởi động lại tiến trình.
//! - `available` và `load` dùng cùng effective permissions của session; catalog không phải
//!   cơ chế bảo mật nên `load` kiểm tra lại quyền tại invocation.
//! - Skill id đến từ LLM chỉ được tra trong index, không bao giờ ghép vào đường dẫn. Entry là
//!   symlink hoặc `SKILL.md` là symlink bị từ chối ngay lúc build; file liên quan (symlink)
//!   không được liệt kê.
//! - Nội dung skill là untrusted context: không cấp thêm quyền và không tự thực thi.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::error::{ConfigReason, OrchestratorError};

const SKILL_FILE: &str = "SKILL.md";
/// Trần đọc `SKILL.md` lúc index (để lấy frontmatter); file lớn hơn bị từ chối.
const MAX_INDEX_READ_BYTES: u64 = 1024 * 1024;
const MAX_RELATED_FILES: usize = 20;
const MAX_RELATED_DEPTH: usize = 3;
/// Dừng duyệt thư mục khi đã gom đủ ứng viên (giữ IO bounded với thư mục khổng lồ).
const MAX_RELATED_SCAN: usize = 200;

mod document;
mod manager;
mod render;
pub use document::*;
pub use manager::valid_skill_id;
pub(crate) use manager::*;
pub(crate) use render::*;
