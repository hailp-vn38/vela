use super::*;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillSummary {
    pub id: String,
    pub name: String,
    pub description: String,
}

/// Kết quả quét Skill Catalog ở chế độ khoan dung.
pub struct SkillCatalogScan {
    /// Các skill hợp lệ, theo thứ tự ID.
    pub skills: Vec<SkillSummary>,
    /// ID mục bị bỏ qua cùng lý do.
    pub skipped: Vec<(String, String)>,
    pub(crate) manager: SkillManager,
}

/// Quét thư mục skill theo cùng quy tắc khoan dung mà `Orchestrator` dùng khi build và reload.
/// Thư mục gốc không tồn tại hoặc không đọc được vẫn là lỗi cấu hình.
pub async fn scan_skill_catalog(
    root: &Path,
    max_skill_bytes: usize,
) -> Result<SkillCatalogScan, OrchestratorError> {
    let (manager, skipped) = SkillManager::scan(root, max_skill_bytes).await?;
    Ok(SkillCatalogScan {
        skills: manager
            .skills
            .values()
            .map(|entry| entry.summary.clone())
            .collect(),
        skipped,
        manager,
    })
}

/// Tài liệu `SKILL.md` chuẩn hóa (single source of truth cho parse + render giữa engine và host).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillDocument {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Tool cần có để làm theo hướng dẫn. Đây là metadata, không phải quyền cấp cho agent.
    pub requires_tools: Vec<String>,
    pub body: String,
}

/// Lỗi parse hoặc render `SKILL.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillDocumentError {
    InvalidId,
    TooLarge { size: usize, max_bytes: usize },
    MissingFrontmatter,
    MissingField(&'static str),
    InvalidField(&'static str),
    EmptyBody,
}

impl std::fmt::Display for SkillDocumentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidId => f.write_str("skill id must match [a-z0-9][a-z0-9_-]{0,63}"),
            Self::TooLarge { size, max_bytes } => write!(
                f,
                "SKILL.md is {size} bytes, exceeding the {max_bytes} byte limit"
            ),
            Self::MissingFrontmatter => {
                f.write_str("SKILL.md needs a frontmatter with name and description")
            }
            Self::MissingField(field) => write!(f, "frontmatter is missing '{field}'"),
            Self::InvalidField(field) => write!(
                f,
                "frontmatter field '{field}' is invalid or contains unsupported characters"
            ),
            Self::EmptyBody => f.write_str("SKILL.md body must not be empty"),
        }
    }
}

impl std::error::Error for SkillDocumentError {}

fn validate_frontmatter_field(
    field: &'static str,
    raw: &str,
    max_chars: usize,
) -> Result<String, SkillDocumentError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(SkillDocumentError::MissingField(field));
    }
    if trimmed.chars().count() > max_chars
        || trimmed
            .chars()
            .any(|c| c == '"' || c == '\r' || c == '\n' || c.is_control())
    {
        return Err(SkillDocumentError::InvalidField(field));
    }
    Ok(trimmed.to_owned())
}

impl SkillDocument {
    /// Parse và kiểm tra toàn vẹn một tệp `SKILL.md`.
    pub fn parse(id: &str, text: &str, max_bytes: usize) -> Result<Self, SkillDocumentError> {
        if !valid_skill_id(id) {
            return Err(SkillDocumentError::InvalidId);
        }
        let size = text.len();
        if size > max_bytes {
            return Err(SkillDocumentError::TooLarge { size, max_bytes });
        }
        let (front, raw_body) =
            parse_frontmatter(text).ok_or(SkillDocumentError::MissingFrontmatter)?;
        let name = validate_frontmatter_field(
            "name",
            front.get("name").map(String::as_str).unwrap_or(""),
            128,
        )?;
        let description = validate_frontmatter_field(
            "description",
            front.get("description").map(String::as_str).unwrap_or(""),
            1024,
        )?;
        let requires_tools = parse_required_tools(
            front
                .get("requires_tools")
                .map(String::as_str)
                .unwrap_or(""),
        )?;
        let body = raw_body.trim().to_owned();
        if body.is_empty() {
            return Err(SkillDocumentError::EmptyBody);
        }
        Ok(Self {
            id: id.to_owned(),
            name,
            description,
            requires_tools,
            body,
        })
    }

    /// Render lại `SKILL.md` theo đúng định dạng mà `parse_frontmatter` đọc lại không suy hao.
    pub fn render(&self) -> Result<String, SkillDocumentError> {
        if !valid_skill_id(&self.id) {
            return Err(SkillDocumentError::InvalidId);
        }
        let name = validate_frontmatter_field("name", &self.name, 128)?;
        let description = validate_frontmatter_field("description", &self.description, 1024)?;
        let requires_tools = normalize_required_tools(&self.requires_tools)?;
        let body = self.body.trim();
        if body.is_empty() {
            return Err(SkillDocumentError::EmptyBody);
        }
        let requirements_line = if requires_tools.is_empty() {
            String::new()
        } else {
            format!("requires_tools: {}\n", requires_tools.join(", "))
        };
        Ok(format!(
            "---\nname: \"{}\"\ndescription: \"{}\"\n{}---\n\n{}\n",
            name, description, requirements_line, body
        ))
    }
}

fn parse_required_tools(raw: &str) -> Result<Vec<String>, SkillDocumentError> {
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    normalize_required_tools(
        &raw.split(',')
            .map(str::trim)
            .map(str::to_owned)
            .collect::<Vec<_>>(),
    )
}

fn normalize_required_tools(tools: &[String]) -> Result<Vec<String>, SkillDocumentError> {
    let mut seen = BTreeSet::new();
    let mut normalized = Vec::new();
    for tool in tools {
        let tool = tool.trim();
        if !crate::tool::valid_tool_name(tool) {
            return Err(SkillDocumentError::InvalidField("requires_tools"));
        }
        if seen.insert(tool.to_owned()) {
            normalized.push(tool.to_owned());
        }
    }
    Ok(normalized)
}

/// Báo cáo kết quả `Orchestrator::reload_skills()`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SkillReloadReport {
    pub loaded: Vec<String>,
    pub skipped: Vec<(String, String)>,
}
