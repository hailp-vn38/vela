-- Reads by session (history, family delete) and the startup/stale sweep of running tools.
CREATE INDEX idx_invocations_session ON tool_invocations(session_id);
CREATE INDEX idx_invocations_running ON tool_invocations(run_id) WHERE status = 'running';
