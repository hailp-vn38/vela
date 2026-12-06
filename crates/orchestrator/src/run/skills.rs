//! Skill catalog: scan, reload and read.
use super::Orchestrator;
use crate::skill::SkillManager;
use crate::{
    ErrorCode, OrchestratorError, SkillCatalogScan, SkillDocument, SkillReloadReport,
    scan_skill_catalog, valid_skill_id,
};

pub struct Skills<'a>(pub(super) &'a Orchestrator);

impl Skills<'_> {
    /// Scans the configured skills directory without touching the live catalog. Without a
    /// directory the scan is empty.
    pub async fn scan(&self) -> Result<SkillCatalogScan, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.scan_unguarded().await
    }

    async fn scan_unguarded(&self) -> Result<SkillCatalogScan, OrchestratorError> {
        let max = self.0.runtime.skill_max_bytes;
        match &self.0.skills_dir {
            Some(dir) => scan_skill_catalog(dir, max).await,
            None => Ok(SkillCatalogScan {
                skills: Vec::new(),
                skipped: Vec::new(),
                manager: SkillManager::empty(max),
            }),
        }
    }

    /// Rescans the directory (skipping malformed or duplicate skills) and swaps the catalog for
    /// runs that start afterwards. A running run keeps the catalog it started with.
    pub async fn reload(&self) -> Result<SkillReloadReport, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        let scanned = self.scan_unguarded().await?;
        let loaded = scanned.manager.skill_ids();
        self.0.skills.replace(scanned.manager);
        Ok(SkillReloadReport {
            loaded,
            skipped: scanned.skipped,
        })
    }

    /// The parsed `SKILL.md` of a loaded skill.
    pub async fn get(&self, id: &str) -> Result<SkillDocument, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        let not_found = || OrchestratorError::new(ErrorCode::NotFound, "skill not found");
        if !valid_skill_id(id) {
            return Err(not_found());
        }
        let current = self.0.skills.current();
        let dir = current.dir_of(id).ok_or_else(not_found)?;
        let text = tokio::fs::read_to_string(dir.join("SKILL.md"))
            .await
            .map_err(|error| OrchestratorError::storage("read SKILL.md", &error))?;
        SkillDocument::parse(id, &text, self.0.runtime.skill_max_bytes)
            .map_err(|error| OrchestratorError::new(ErrorCode::InvalidInput, error.to_string()))
    }
}
