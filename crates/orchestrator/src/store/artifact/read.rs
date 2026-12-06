use super::*;
impl SessionStore {
    /// Một trang artifact của turn (gồm artifact của child turn do turn đó ủy quyền), tối đa
    /// `fetch_limit` row, kèm `created_at` để dựng cursor.
    pub(crate) async fn artifact_turn_page_rows(
        &self,
        owner_id: &str,
        workspace_id: &str,
        session_id: &str,
        turn_id: &str,
        after: (i64, &str),
        fetch_limit: i64,
    ) -> Result<Vec<(i64, ArtifactRef)>, OrchestratorError> {
        let rows = sqlx::query(
            "SELECT a.created_at, a.id, a.role, a.name, a.mime_type, a.size_bytes, a.sha256 \
             FROM artifacts a \
             WHERE a.owner_id = ?1 AND a.workspace_id = ?2 \
               AND ( \
                 (a.session_id = ?3 AND a.turn_id = ?4) \
                 OR EXISTS ( \
                   SELECT 1 FROM tool_invocations ti \
                   JOIN agent_runs r ON r.id = ti.run_id \
                   WHERE r.session_id = ?3 AND r.turn_id = ?4 \
                     AND ti.child_session_id = a.session_id \
                     AND ti.child_turn_id = a.turn_id \
                 ) \
               ) \
               AND (a.created_at > ?5 OR (a.created_at = ?5 AND a.id > ?6)) \
             ORDER BY a.created_at ASC, a.id ASC \
             LIMIT ?7",
        )
        .bind(owner_id)
        .bind(workspace_id)
        .bind(session_id)
        .bind(turn_id)
        .bind(after.0)
        .bind(after.1)
        .bind(fetch_limit)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| OrchestratorError::storage("list turn artifacts", &e))?;

        rows.iter()
            .map(|row| {
                let created_at: i64 = row
                    .try_get("created_at")
                    .map_err(|e| OrchestratorError::storage("read created_at", &e))?;
                Ok((created_at, ref_from_row(row)?))
            })
            .collect()
    }

    /// Toàn bộ các artifact đã commit trong phạm vi một session family (`root_session_id`),
    /// gồm cả Root và các Child session trực thuộc, sắp xếp theo `(created_at ASC, id ASC)`.
    pub(crate) async fn artifact_family_rows(
        &self,
        owner_id: &str,
        workspace_id: &str,
        root_session_id: &str,
        fetch_limit: i64,
    ) -> Result<Vec<FamilyArtifact>, OrchestratorError> {
        let rows = sqlx::query(
            "SELECT a.id, a.session_id, a.turn_id, a.producer_invocation_id, a.role, \
                    a.name, a.mime_type, a.size_bytes, a.sha256, a.created_at, \
                    s.agent_id AS producer_agent_id, \
                    ti.tool_name AS producer_tool_name \
             FROM artifacts a \
             JOIN sessions s ON s.id = a.session_id \
             LEFT JOIN tool_invocations ti ON ti.id = a.producer_invocation_id \
             WHERE a.owner_id = ?1 AND a.workspace_id = ?2 \
               AND (s.id = ?3 OR s.parent_session_id = ?3) \
             ORDER BY a.created_at ASC, a.id ASC \
             LIMIT ?4",
        )
        .bind(owner_id)
        .bind(workspace_id)
        .bind(root_session_id)
        .bind(fetch_limit)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| OrchestratorError::storage("list family artifacts", &e))?;

        rows.iter()
            .map(|row| family_artifact_from_row(row, Some(root_session_id)))
            .collect()
    }

    /// Toàn bộ các artifact đã commit trong `SessionStore` trên mọi session family,
    /// kèm `root_session_id = COALESCE(s.parent_session_id, s.id)`, sắp xếp `(created_at DESC, id DESC)`.
    pub(crate) async fn artifact_all_family_rows(
        &self,
        fetch_limit: i64,
    ) -> Result<Vec<FamilyArtifact>, OrchestratorError> {
        let rows = sqlx::query(
            "SELECT a.id, a.session_id, a.turn_id, a.producer_invocation_id, a.role, \
                    a.name, a.mime_type, a.size_bytes, a.sha256, a.created_at, \
                    COALESCE(s.parent_session_id, s.id) AS root_session_id, \
                    s.agent_id AS producer_agent_id, \
                    ti.tool_name AS producer_tool_name \
             FROM artifacts a \
             JOIN sessions s ON s.id = a.session_id \
             LEFT JOIN tool_invocations ti ON ti.id = a.producer_invocation_id \
             ORDER BY a.created_at DESC, a.id DESC \
             LIMIT ?1",
        )
        .bind(fetch_limit)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| OrchestratorError::storage("list all family artifacts", &e))?;

        rows.iter()
            .map(|row| family_artifact_from_row(row, None))
            .collect()
    }
}

fn family_artifact_from_row(
    row: &sqlx::sqlite::SqliteRow,
    fixed_root_session_id: Option<&str>,
) -> Result<FamilyArtifact, OrchestratorError> {
    let artifact = ref_from_row(row)?;
    let root_session_id = match fixed_root_session_id {
        Some(id) => id.to_owned(),
        None => row
            .try_get("root_session_id")
            .map_err(|e| OrchestratorError::storage("read root_session_id", &e))?,
    };
    let producer_session_id: String = row
        .try_get("session_id")
        .map_err(|e| OrchestratorError::storage("read artifact session_id", &e))?;
    let producer_agent_id: String = row
        .try_get("producer_agent_id")
        .map_err(|e| OrchestratorError::storage("read producer_agent_id", &e))?;
    let turn_id: String = row
        .try_get("turn_id")
        .map_err(|e| OrchestratorError::storage("read artifact turn_id", &e))?;
    let producer_invocation_id: Option<String> = row
        .try_get("producer_invocation_id")
        .map_err(|e| OrchestratorError::storage("read producer_invocation_id", &e))?;
    let producer_tool_name: Option<String> = row
        .try_get("producer_tool_name")
        .map_err(|e| OrchestratorError::storage("read producer_tool_name", &e))?;
    let created_at: i64 = row
        .try_get("created_at")
        .map_err(|e| OrchestratorError::storage("read created_at", &e))?;
    Ok(FamilyArtifact {
        artifact,
        root_session_id,
        producer_session_id,
        producer_agent_id,
        turn_id,
        producer_invocation_id,
        producer_tool_name,
        created_at,
    })
}

pub(super) fn ref_from_row(
    row: &sqlx::sqlite::SqliteRow,
) -> Result<ArtifactRef, OrchestratorError> {
    let role_str: String = row
        .try_get("role")
        .map_err(|e| OrchestratorError::storage("read artifact role", &e))?;
    let role = ArtifactRole::parse(&role_str).ok_or_else(|| {
        OrchestratorError::new(ErrorCode::Internal, "unknown artifact role in store")
    })?;
    let size: i64 = row
        .try_get("size_bytes")
        .map_err(|e| OrchestratorError::storage("read artifact size", &e))?;
    Ok(ArtifactRef {
        id: row
            .try_get("id")
            .map_err(|e| OrchestratorError::storage("read artifact id", &e))?,
        name: row
            .try_get("name")
            .map_err(|e| OrchestratorError::storage("read artifact name", &e))?,
        mime_type: row
            .try_get("mime_type")
            .map_err(|e| OrchestratorError::storage("read artifact mime", &e))?,
        size_bytes: size.max(0) as u64,
        sha256: row
            .try_get("sha256")
            .map_err(|e| OrchestratorError::storage("read artifact sha256", &e))?,
        role,
    })
}

pub(super) fn stored_from_row(
    row: &sqlx::sqlite::SqliteRow,
) -> Result<StoredArtifact, OrchestratorError> {
    Ok(StoredArtifact {
        artifact: ref_from_row(row)?,
        owner_id: row
            .try_get("owner_id")
            .map_err(|e| OrchestratorError::storage("read artifact owner", &e))?,
        workspace_id: row
            .try_get("workspace_id")
            .map_err(|e| OrchestratorError::storage("read artifact workspace", &e))?,
        root_session_id: row
            .try_get("root_session_id")
            .map_err(|e| OrchestratorError::storage("read artifact root session", &e))?,
        producer_invocation_id: row
            .try_get("producer_invocation_id")
            .map_err(|e| OrchestratorError::storage("read producer invocation", &e))?,
        storage_key: row
            .try_get("storage_key")
            .map_err(|e| OrchestratorError::storage("read storage key", &e))?,
    })
}
