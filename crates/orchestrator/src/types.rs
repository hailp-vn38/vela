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
