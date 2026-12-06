//! Đọc đoạn văn bản có giới hạn của artifact cho built-in tool `artifact_read` của model.

use super::errors::*;
use super::store::ArtifactStore;
use crate::error::ErrorCode;
use crate::tool::{ToolError, ToolScope};
use crate::types::ArtifactRef;

impl ArtifactStore {
    /// Đọc một đoạn văn bản UTF-8 có giới hạn cho built-in tool `artifact_read` của model
    /// trong phạm vi cùng `(owner_id, workspace_id, root_session_id)` (docs/17 §17.3, §17.5).
    /// Luôn xác minh toàn vẹn SHA-256 của file committed trước khi trích xuất đoạn con.
    pub(crate) async fn read_model_excerpt(
        &self,
        scope: &ToolScope,
        artifact_id: &str,
        offset_bytes: u64,
        max_bytes: usize,
    ) -> Result<(ArtifactRef, String, bool), ToolError> {
        let stored = self
            .load_stored(artifact_id)
            .await
            .map_err(|_| ToolError {
                code: CODE_ARTIFACT_UNAVAILABLE.into(),
                message: "could not read artifact metadata".into(),
            })?
            .ok_or_else(|| ToolError {
                code: CODE_ARTIFACT_NOT_FOUND.into(),
                message: "artifact not found".into(),
            })?;
        if stored.owner_id != scope.owner_id
            || stored.workspace_id != scope.workspace_id
            || stored.root_session_id != scope.root_session_id
        {
            return Err(ToolError {
                code: CODE_ARTIFACT_PERMISSION_DENIED.into(),
                message: "artifact is outside the session family scope".into(),
            });
        }
        let reader = self
            .open_verified_reader(
                stored.artifact.clone(),
                &stored.storage_key,
                self.limits.max_bytes,
            )
            .await
            .map_err(|e| ToolError {
                code: CODE_ARTIFACT_INTEGRITY.into(),
                message: e.message().to_owned(),
            })?;
        let text = reader.read_to_string().await.map_err(|e| match e.code() {
            ErrorCode::InvalidInput => ToolError {
                code: CODE_ARTIFACT_INVALID_INPUT.into(),
                message: e.message().to_owned(),
            },
            _ => ToolError {
                code: CODE_ARTIFACT_INTEGRITY.into(),
                message: e.message().to_owned(),
            },
        })?;
        let total = text.len();
        let mut start = usize::try_from(offset_bytes).unwrap_or(total).min(total);
        while start > 0 && !text.is_char_boundary(start) {
            start -= 1;
        }
        let mut end = start.saturating_add(max_bytes).min(total);
        while end > start && !text.is_char_boundary(end) {
            end -= 1;
        }
        let has_more = end < total;
        Ok((stored.artifact, text[start..end].to_owned(), has_more))
    }
}
