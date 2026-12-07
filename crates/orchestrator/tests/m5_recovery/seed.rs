//! Writes half-finished runs straight into SQLite for the recovery tests.
use super::*;


/// Dựng dở dang trực tiếp trong SQLite (process "đã chết"): chỉ dùng khi không có
/// Orchestrator nào đang giữ store.
pub struct Seed<'a> {
    pub conn: &'a mut SqliteConnection,
    pub sid: String,
    pub seq: i64,
    pub agent: (&'static str, &'static str),
}

impl<'a> Seed<'a> {
    pub fn new(conn: &'a mut SqliteConnection, sid: &str) -> Self {
        Self {
            conn,
            sid: sid.into(),
            seq: 1,
            agent: ("root", "model-x"),
        }
    }

    /// Run của session này thuộc agent `reviewer` (child).
    pub fn for_reviewer(mut self) -> Self {
        self.agent = ("reviewer", "model-y");
        self
    }

    pub async fn user(&mut self, text: &str) {
        self.message(None, "user", json!({ "text": text }), None, None)
            .await;
    }

    pub async fn message(
        &mut self,
        run: Option<&str>,
        role: &str,
        content: Value,
        call_id: Option<&str>,
        invocation: Option<&str>,
    ) -> String {
        let id = format!("{}-msg-{}", self.sid, self.seq);
        sqlx::query(
            "INSERT INTO messages(id, session_id, sequence, role, content_json, tool_call_id, \
             tool_invocation_id, run_id) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )
        .bind(&id)
        .bind(&self.sid)
        .bind(self.seq)
        .bind(role)
        .bind(content.to_string())
        .bind(call_id)
        .bind(invocation)
        .bind(run)
        .execute(&mut *self.conn)
        .await
        .unwrap();
        self.seq += 1;
        id
    }

    pub async fn run(
        &mut self,
        id: &str,
        turn: &str,
        attempt: i64,
        fingerprint: &str,
        status: &str,
        code: Option<&str>,
    ) {
        sqlx::query(
            "INSERT INTO agent_runs(id, session_id, agent_id, turn_id, resume_attempt, \
             provider_id, model_id, provider_config_fingerprint, status, error_code) \
             VALUES(?1, ?2, ?3, ?4, ?5, 'fake', ?6, ?7, ?8, ?9)",
        )
        .bind(id)
        .bind(&self.sid)
        .bind(self.agent.0)
        .bind(turn)
        .bind(attempt)
        .bind(self.agent.1)
        .bind(fingerprint)
        .bind(status)
        .bind(code)
        .execute(&mut *self.conn)
        .await
        .unwrap();
    }

    /// Assistant message với tool calls `(provider call id, tool, text arg)`.
    pub async fn assistant_calls(&mut self, run: &str, calls: &[(&str, &str)]) -> String {
        let tool_calls: Vec<Value> = calls
            .iter()
            .map(|(id, tool)| json!({ "id": id, "name": tool, "arguments": args_of(tool) }))
            .collect();
        self.message(
            Some(run),
            "assistant",
            json!({ "text": "", "tool_calls": tool_calls }),
            None,
            None,
        )
        .await
    }

    /// `(invocation id, provider call id, tool, status)`.
    pub async fn invocation(
        &mut self,
        run: &str,
        assistant_msg: &str,
        inv: &str,
        call_id: &str,
        tool: &str,
        status: &str,
    ) {
        sqlx::query(
            "INSERT INTO tool_invocations(id, session_id, run_id, tool_call_id, \
             assistant_message_id, tool_name, arguments_json, status) \
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?8, ?7)",
        )
        .bind(inv)
        .bind(&self.sid)
        .bind(run)
        .bind(call_id)
        .bind(assistant_msg)
        .bind(tool)
        .bind(status)
        .bind(args_of(tool).to_string())
        .execute(&mut *self.conn)
        .await
        .unwrap();
    }

    pub async fn settle(&mut self, run: &str, inv: &str, call_id: &str, text: &str) {
        sqlx::query(
            "UPDATE tool_invocations SET status = 'completed', \
             result_json = '{\"content\":\"done\"}' WHERE id = ?1",
        )
        .bind(inv)
        .execute(&mut *self.conn)
        .await
        .unwrap();
        self.message(
            Some(run),
            "tool",
            json!({ "text": text, "is_error": false }),
            Some(call_id),
            Some(inv),
        )
        .await;
    }

    pub async fn finish(self) {
        sqlx::query("UPDATE sessions SET next_sequence = ?2 WHERE id = ?1")
            .bind(&self.sid)
            .bind(self.seq)
            .execute(&mut *self.conn)
            .await
            .unwrap();
    }
}
