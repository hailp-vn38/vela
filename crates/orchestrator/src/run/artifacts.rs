//! Committed artifacts seen from the host: add, list, open and back up.
use super::Orchestrator;
use crate::artifact::{ArtifactDownload, ArtifactWriteScope};
use crate::store::DB_FILE;
use crate::types::FamilyArtifact;
use crate::{
    ArtifactInput, ArtifactRef, CallerContext, ErrorCode, OrchestratorError, Page, PageRequest,
};
use std::path::Path;

pub struct Artifacts<'a>(pub(super) &'a Orchestrator);

impl Artifacts<'_> {
    /// Attaches a host-produced file to an existing turn of the caller's session.
    pub async fn put(
        &self,
        caller: &CallerContext,
        session_id: &str,
        turn_id: &str,
        input: ArtifactInput,
    ) -> Result<ArtifactRef, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0.store.authorize(caller, session_id).await?;
        if !self
            .0
            .store
            .artifact_turn_exists(session_id, turn_id)
            .await?
        {
            return Err(OrchestratorError::new(
                ErrorCode::NotFound,
                "turn not found",
            ));
        }
        let scope = ArtifactWriteScope {
            owner_id: caller.owner_id.clone(),
            workspace_id: caller.workspace_id.clone(),
            session_id: session_id.to_owned(),
            turn_id: turn_id.to_owned(),
            run_id: String::new(),
            producer_invocation_id: None,
        };
        self.0
            .artifacts
            .put(&scope, input)
            .await
            .map_err(crate::artifact::map_tool_error_to_orchestrator)
    }

    /// Committed artifacts of one turn, in creation order.
    pub async fn list(
        &self,
        caller: &CallerContext,
        session_id: &str,
        turn_id: &str,
        page: PageRequest,
    ) -> Result<Page<ArtifactRef>, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0
            .artifacts
            .list_for_turn(caller, session_id, turn_id, page)
            .await
    }

    /// Committed artifacts of a whole session family, in creation order.
    pub async fn list_family(
        &self,
        caller: &CallerContext,
        root_session_id: &str,
    ) -> Result<Vec<FamilyArtifact>, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0
            .artifacts
            .list_for_family(caller, root_session_id)
            .await
    }

    /// Every committed artifact of every family, newest first (host catalog).
    pub async fn list_all_families(&self) -> Result<Vec<FamilyArtifact>, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0.artifacts.list_all_families().await
    }

    /// Opens a committed artifact; bytes are limited by `download_max_bytes` and verified
    /// against their SHA-256 while reading. The local path is never exposed.
    pub async fn open(
        &self,
        caller: &CallerContext,
        artifact_id: &str,
    ) -> Result<ArtifactDownload, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0.artifacts.open_for_host(caller, artifact_id).await
    }

    /// Like [`Self::open`], but `NotFound` unless the artifact belongs to that family.
    pub async fn open_family(
        &self,
        caller: &CallerContext,
        root_session_id: &str,
        artifact_id: &str,
    ) -> Result<ArtifactDownload, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0
            .artifacts
            .open_for_family(caller, root_session_id, artifact_id)
            .await
    }

    /// Writes a consistent copy of the database (`VACUUM INTO`) and of the committed artifacts it
    /// refers to into `dest_dir`.
    pub async fn backup_to(&self, dest_dir: impl AsRef<Path>) -> Result<(), OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        let dest = dest_dir.as_ref();
        if dest.as_os_str().is_empty() || dest == self.0.store_dir {
            return Err(OrchestratorError::new(
                ErrorCode::InvalidInput,
                "backup destination must be a distinct non-empty directory",
            ));
        }
        let dest_db = dest.join(DB_FILE);
        if tokio::fs::try_exists(&dest_db).await.unwrap_or(false) {
            return Err(OrchestratorError::new(
                ErrorCode::InvalidInput,
                "backup destination already contains an orchestrator database",
            ));
        }
        tokio::fs::create_dir_all(dest)
            .await
            .map_err(|e| OrchestratorError::storage("create backup dir", &e))?;
        let keys = self.0.store.backup_sqlite_to(&dest_db).await?;
        self.0.artifacts.backup_committed_to(dest, &keys).await
    }
}
