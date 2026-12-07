use super::*;
pub(super) struct SkillEntry {
    pub(super) summary: SkillSummary,
    dir: PathBuf,
    /// `None` khi `SKILL.md` vượt `max_bytes`: vẫn có trong catalog nhưng `load` báo lỗi rõ.
    body: Option<String>,
    size: usize,
    related_files: Vec<String>,
}

pub(crate) struct LoadedSkill {
    pub id: String,
    pub name: String,
    pub directory: PathBuf,
    pub content: String,
    pub related_files: Vec<String>,
}

/// Lỗi kỹ thuật của `skill(id)`; mã ổn định theo docs/04 §4.5.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SkillError {
    NotFound,
    PermissionDenied,
    Invalid(String),
}

impl SkillError {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::NotFound => "SKILL_NOT_FOUND",
            Self::PermissionDenied => "PERMISSION_DENIED",
            Self::Invalid(_) => "INVALID_SKILL",
        }
    }

    pub(crate) fn message(&self) -> String {
        match self {
            Self::NotFound => "skill not found".into(),
            Self::PermissionDenied => "the skill is not permitted for this session".into(),
            Self::Invalid(m) => m.clone(),
        }
    }
}

pub(crate) struct SkillManager {
    pub(super) skills: BTreeMap<String, SkillEntry>,
    max_bytes: usize,
}

pub fn valid_skill_id(id: &str) -> bool {
    let mut chars = id.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit())
        && id.len() <= 64
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

fn invalid(id: &str, msg: &str) -> OrchestratorError {
    OrchestratorError::config(ConfigReason::InvalidSkill, format!("skill '{id}': {msg}"))
}

impl SkillManager {
    pub(crate) fn empty(max_bytes: usize) -> Self {
        Self {
            skills: BTreeMap::new(),
            max_bytes,
        }
    }

    /// Quét `root` theo chế độ khoan dung cho cả build lẫn reload.
    pub(super) async fn scan(
        root: &Path,
        max_bytes: usize,
    ) -> Result<(Self, Vec<(String, String)>), OrchestratorError> {
        let bad_root = |m: &str| OrchestratorError::config(ConfigReason::InvalidSkillsDir, m);
        let root = tokio::fs::canonicalize(root)
            .await
            .map_err(|_| bad_root("skills_dir must be an existing directory"))?;
        if !tokio::fs::metadata(&root)
            .await
            .map(|m| m.is_dir())
            .unwrap_or(false)
        {
            return Err(bad_root("skills_dir must be an existing directory"));
        }

        let mut names = Vec::new();
        let mut rd = tokio::fs::read_dir(&root)
            .await
            .map_err(|_| bad_root("skills_dir is not readable"))?;
        while let Some(entry) = rd
            .next_entry()
            .await
            .map_err(|_| bad_root("skills_dir is not readable"))?
        {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
        names.sort();

        let mut skills = BTreeMap::new();
        let mut by_name: BTreeMap<String, String> = BTreeMap::new();
        let mut skipped = Vec::new();
        for id in names {
            let path = root.join(&id);
            let Ok(meta) = tokio::fs::symlink_metadata(&path).await else {
                skipped.push((id, "entry is not readable".into()));
                continue;
            };
            if meta.file_type().is_symlink() {
                tracing::warn!(skill_id = %id, "skipping symlinked skill entry during reload");
                skipped.push((id, "skill entries must not be symlinks".into()));
                continue;
            }
            if !meta.is_dir() {
                continue;
            }
            if !valid_skill_id(&id) {
                tracing::warn!(skill_id = %id, "skipping skill directory with invalid id during reload");
                skipped.push((
                    id,
                    "id must match [a-z0-9][a-z0-9_-]{0,63} (directory name)".into(),
                ));
                continue;
            }
            let Ok(dir) = tokio::fs::canonicalize(&path).await else {
                skipped.push((id, "directory is not readable".into()));
                continue;
            };
            if !dir.starts_with(&root) {
                skipped.push((id, "directory escapes the skills root".into()));
                continue;
            }
            let skill_file = dir.join(SKILL_FILE);
            match tokio::fs::symlink_metadata(&skill_file).await {
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    let reason = "SKILL.md is missing".to_owned();
                    tracing::warn!(skill_id = %id, %reason, "skipping skill directory without SKILL.md");
                    skipped.push((id, reason));
                    continue;
                }
                Err(_) => {
                    let reason = "SKILL.md is not readable".to_owned();
                    tracing::warn!(skill_id = %id, %reason, "skipping unreadable skill directory");
                    skipped.push((id, reason));
                    continue;
                }
            }
            match Self::index_one(&id, dir, max_bytes).await {
                Ok(entry) => {
                    if let Some(other) = by_name.get(&entry.summary.name) {
                        let reason = format!(
                            "duplicate frontmatter name '{}' (already used by '{}')",
                            entry.summary.name, other
                        );
                        tracing::warn!(skill_id = %id, %reason, "skipping duplicate skill during reload");
                        skipped.push((id, reason));
                        continue;
                    }
                    by_name.insert(entry.summary.name.clone(), id.clone());
                    skills.insert(id, entry);
                }
                Err(err) => {
                    let reason = err.to_string();
                    tracing::warn!(skill_id = %id, %reason, "skipping malformed skill during reload");
                    skipped.push((id, reason));
                }
            }
        }
        Ok((Self { skills, max_bytes }, skipped))
    }

    pub(crate) fn dir_of(&self, id: &str) -> Option<&Path> {
        self.skills.get(id).map(|e| e.dir.as_path())
    }

    pub(crate) fn skill_ids(&self) -> Vec<String> {
        self.skills.keys().cloned().collect()
    }

    async fn index_one(
        id: &str,
        dir: PathBuf,
        max_bytes: usize,
    ) -> Result<SkillEntry, OrchestratorError> {
        let file = dir.join(SKILL_FILE);
        let meta = tokio::fs::symlink_metadata(&file)
            .await
            .map_err(|_| invalid(id, "SKILL.md is missing"))?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err(invalid(
                id,
                "SKILL.md must be a regular file, not a symlink",
            ));
        }
        if meta.len() > MAX_INDEX_READ_BYTES {
            return Err(invalid(id, "SKILL.md is too large to index"));
        }
        let canon = tokio::fs::canonicalize(&file)
            .await
            .map_err(|_| invalid(id, "SKILL.md is not readable"))?;
        if !canon.starts_with(&dir) {
            return Err(invalid(id, "SKILL.md escapes the skill directory"));
        }
        let text = tokio::fs::read_to_string(&file)
            .await
            .map_err(|_| invalid(id, "SKILL.md must be readable UTF-8 text"))?;
        let doc = SkillDocument::parse(id, &text, MAX_INDEX_READ_BYTES as usize)
            .map_err(|e| invalid(id, &e.to_string()))?;
        let size = text.len();
        let related_files = list_related(&dir).await;
        Ok(SkillEntry {
            summary: SkillSummary {
                id: doc.id,
                name: doc.name,
                description: doc.description,
            },
            dir,
            body: (size <= max_bytes).then_some(doc.body),
            size,
            related_files,
        })
    }

    pub(crate) fn contains(&self, id: &str) -> bool {
        self.skills.contains_key(id)
    }

    /// Catalog theo effective permissions; skill bị từ chối không lộ metadata.
    pub(crate) fn available(&self, allowed: &BTreeSet<String>) -> Vec<SkillSummary> {
        self.skills
            .values()
            .filter(|e| allowed.contains(&e.summary.id))
            .map(|e| e.summary.clone())
            .collect()
    }

    /// Kiểm tra quyền **tại invocation** (cùng permission snapshot với `available`).
    pub(crate) fn load(
        &self,
        allowed: &BTreeSet<String>,
        id: &str,
    ) -> Result<LoadedSkill, SkillError> {
        if !valid_skill_id(id) {
            return Err(SkillError::Invalid("skill id is not valid".into()));
        }
        if !allowed.contains(id) {
            return Err(SkillError::PermissionDenied);
        }
        let entry = self.skills.get(id).ok_or(SkillError::NotFound)?;
        let Some(body) = &entry.body else {
            return Err(SkillError::Invalid(format!(
                "SKILL.md is {} bytes, over the {} byte limit; it is not truncated silently",
                entry.size, self.max_bytes
            )));
        };
        Ok(LoadedSkill {
            id: entry.summary.id.clone(),
            name: entry.summary.name.clone(),
            directory: entry.dir.clone(),
            content: body.clone(),
            related_files: entry.related_files.clone(),
        })
    }
}

/// Skill catalog shared by the runtime: `replace` affects runs that start afterwards, while
/// `pinned` gives a run a fixed snapshot for its whole life.
#[derive(Clone)]
pub(crate) struct SkillHandle(std::sync::Arc<std::sync::RwLock<std::sync::Arc<SkillManager>>>);

impl SkillHandle {
    pub(crate) fn new(manager: SkillManager) -> Self {
        Self(std::sync::Arc::new(std::sync::RwLock::new(std::sync::Arc::new(manager))))
    }

    pub(crate) fn current(&self) -> std::sync::Arc<SkillManager> {
        self.0.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub(crate) fn replace(&self, manager: SkillManager) {
        *self.0.write().unwrap_or_else(|p| p.into_inner()) = std::sync::Arc::new(manager);
    }

    pub(crate) fn pinned(&self) -> Self {
        Self(std::sync::Arc::new(std::sync::RwLock::new(self.current())))
    }
}
