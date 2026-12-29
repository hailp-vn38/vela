use super::*;
impl SessionStore {
    /// Turn của session theo thứ tự tạo, mỗi turn kèm attempt mới nhất và input của user.
    pub(crate) async fn list_turns(
        &self,
        caller: &CallerContext,
        session_id: &str,
        page: PageRequest,
        max_page: u32,
    ) -> Result<Page<TurnSummary>, OrchestratorError> {
        self.authorize(caller, session_id).await?;
        let scope = format!("turns:{session_id}");
        let after = cursor_after(&page, &scope)?.unwrap_or(0);
        let limit = page_limit(&page, max_page);
        let turns = sqlx::query(
            "SELECT turn_id, MIN(rowid) AS first, COUNT(*) AS attempts FROM agent_runs \
             WHERE session_id = ?1 GROUP BY turn_id HAVING MIN(rowid) > ?2 \
             ORDER BY first LIMIT ?3",
        )
        .bind(session_id)
        .bind(after)
        .bind(i64::from(limit) + 1)
        .fetch_all(&self.pool)
        .await
        .map_err(db("list turns"))?;

        let mut items = Vec::with_capacity(turns.len());
        for turn in &turns {
            let first: i64 = turn.try_get("first").map_err(db("read turn"))?;
            let turn_id: String = turn.try_get("turn_id").map_err(db("read turn"))?;
            let attempts: i64 = turn.try_get("attempts").map_err(db("read turn"))?;
            // Phần tử thừa chỉ để biết còn trang sau; không cần dựng chi tiết.
            if items.len() >= limit as usize {
                items.push((first, None));
                continue;
            }
            let sql = format!(
                "SELECT {RUN_COLUMNS} FROM agent_runs r WHERE r.session_id = ?1 \
                 AND r.turn_id = ?2 ORDER BY r.resume_attempt DESC LIMIT 1"
            );
            let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(session_id)
                .bind(&turn_id)
                .fetch_one(&self.pool)
                .await
                .map_err(db("load latest attempt"))?;
            let latest_run = run_from_row(&row)?;
            let input: Option<String> = sqlx::query_scalar(
                "SELECT content_json FROM messages \
                 WHERE session_id = ?1 AND turn_id = ?2 AND role = 'user' LIMIT 1",
            )
            .bind(session_id)
            .bind(&turn_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(db("load turn input"))?;
            let output = self.load_result(session_id, &turn_id).await?.output;
            items.push((
                first,
                Some(TurnSummary {
                    session_id: session_id.to_owned(),
                    turn_id,
                    input: input.map(|j| text_of(&j)),
                    attempts: u32::try_from(attempts).unwrap_or(u32::MAX),
                    latest_run,
                    output,
                }),
            ));
        }
        let page = paginate(items, limit, &scope);
        Ok(Page {
            items: page.items.into_iter().flatten().collect(),
            next_cursor: page.next_cursor,
        })
    }

    /// Tìm message theo từ khóa trong mọi session thuộc scope của caller, mới nhất trước.
    pub(crate) async fn search_history(
        &self,
        caller: &CallerContext,
        query: &HistorySearch,
        page: PageRequest,
        max_page: u32,
    ) -> Result<Page<HistoryHit>, OrchestratorError> {
        let like = like_pattern(&query.text)?;
        if let Some(root) = &query.root_session_id {
            self.check_root_scope(caller, root).await?;
        }
        let after = cursor_after(&page, "history")?;
        let limit = page_limit(&page, max_page);
        let rows = sqlx::query(
            "SELECT m.rowid AS rid, m.id, m.sequence, m.role, m.content_json, m.run_id, \
             m.tool_call_id, s.id AS sid, COALESCE(s.parent_session_id, s.id) AS root \
             FROM messages m JOIN sessions s ON s.id = m.session_id \
             WHERE s.owner_id = ?1 AND s.workspace_id = ?2 \
             AND m.role IN ('user', 'assistant', 'tool') \
             AND (?3 IS NULL OR m.role = ?3) \
             AND (?4 IS NULL OR s.id = ?4 OR s.parent_session_id = ?4) \
             AND (?5 IS NULL OR m.rowid < ?5) \
             AND json_extract(m.content_json, '$.text') LIKE ?6 ESCAPE '\\' \
             ORDER BY m.rowid DESC LIMIT ?7",
        )
        .bind(&caller.owner_id)
        .bind(&caller.workspace_id)
        .bind(query.role.map(role_str))
        .bind(query.root_session_id.as_deref())
        .bind(after)
        .bind(&like)
        .bind(i64::from(limit) + 1)
        .fetch_all(&self.pool)
        .await
        .map_err(db("search history"))?;
        let items = rows
            .iter()
            .map(|r| {
                let message = message_from_row(r)?;
                let snippet = snippet_of(&message.text, &query.text);
                Ok((
                    r.try_get("rid").map_err(db("read hit"))?,
                    HistoryHit {
                        session_id: r.try_get("sid").map_err(db("read hit"))?,
                        root_session_id: r.try_get("root").map_err(db("read hit"))?,
                        message,
                        snippet,
                    },
                ))
            })
            .collect::<Result<Vec<_>, OrchestratorError>>()?;
        Ok(paginate(items, limit, "history"))
    }
}
