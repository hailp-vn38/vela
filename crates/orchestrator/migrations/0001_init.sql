-- Fresh schema consolidated from orchestrator-agent 0.7.1 migrations 0001–0008.

CREATE TABLE "agent_runs" (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE RESTRICT,
    agent_id TEXT NOT NULL,
    turn_id TEXT NOT NULL,
    resume_attempt INTEGER NOT NULL DEFAULT 0 CHECK (resume_attempt >= 0),
    provider_id TEXT NOT NULL,
    model_id TEXT NOT NULL,
    provider_config_fingerprint TEXT,
    final_message_id TEXT REFERENCES messages(id),
    status TEXT NOT NULL DEFAULT 'running'
        CHECK (status IN (
            'running',
            'completed',
            'failed',
            'cancelled',
            'timed_out',
            'interrupted',
            'waiting_retry',
            'waiting_user'
        )),
    steps INTEGER NOT NULL DEFAULT 0 CHECK (steps >= 0),
    input_tokens INTEGER NOT NULL DEFAULT 0 CHECK (input_tokens >= 0),
    output_tokens INTEGER NOT NULL DEFAULT 0 CHECK (output_tokens >= 0),
    started_at INTEGER NOT NULL DEFAULT (unixepoch()),
    finished_at INTEGER,
    error_code TEXT,
    error_message TEXT,
    next_attempt_at INTEGER,
    retry_reason TEXT, budget_json TEXT
    CHECK (budget_json IS NULL OR json_valid(budget_json)),
    CHECK ((status = 'waiting_retry') = (next_attempt_at IS NOT NULL))
);

CREATE TABLE artifacts (
    id TEXT PRIMARY KEY,
    owner_id TEXT NOT NULL,
    workspace_id TEXT NOT NULL,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE RESTRICT,
    turn_id TEXT NOT NULL,
    producer_invocation_id TEXT REFERENCES tool_invocations(id), -- internal stable invocation key
    role TEXT NOT NULL CHECK(role IN ('primary','intermediate')),
    name TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    size_bytes INTEGER NOT NULL CHECK(size_bytes >= 0),
    sha256 TEXT NOT NULL,
    storage_key TEXT NOT NULL UNIQUE,
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
);

CREATE TABLE llm_attempts (
    id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES agent_runs(id),
    step INTEGER NOT NULL,
    started_at INTEGER NOT NULL DEFAULT (unixepoch()),
    first_byte_ms INTEGER,
    last_activity_ms INTEGER,
    chars_received INTEGER NOT NULL DEFAULT 0,
    outcome TEXT NOT NULL
);

CREATE TABLE messages (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE RESTRICT,
    sequence INTEGER NOT NULL CHECK (sequence >= 1),
    role TEXT NOT NULL CHECK (role IN ('user','assistant','tool','synthetic','compaction')),
    content_json TEXT NOT NULL CHECK (json_valid(content_json)),
    tool_call_id TEXT, -- provider ID, not session-wide unique
    tool_invocation_id TEXT REFERENCES tool_invocations(id), -- set on tool result messages
    run_id TEXT REFERENCES agent_runs(id), -- optional for input/synthetic; required by runner for assistant/tool
    created_at INTEGER NOT NULL DEFAULT (unixepoch()), turn_id TEXT,
    UNIQUE (session_id, sequence)
);

CREATE TABLE sessions (
    id TEXT PRIMARY KEY,
    parent_session_id TEXT REFERENCES sessions(id) ON DELETE RESTRICT,
    agent_id TEXT NOT NULL,
    owner_id TEXT NOT NULL DEFAULT 'local',
    workspace_id TEXT NOT NULL DEFAULT 'default',
    status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','archived')),
    next_sequence INTEGER NOT NULL DEFAULT 1 CHECK (next_sequence >= 1),
    state_revision INTEGER NOT NULL DEFAULT 0 CHECK (state_revision >= 0),
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch()), permissions_json TEXT
    CHECK (permissions_json IS NULL OR json_valid(permissions_json)),
    CHECK (id <> COALESCE(parent_session_id,''))
);

CREATE TABLE tool_invocations (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE RESTRICT,
    run_id TEXT NOT NULL REFERENCES agent_runs(id) ON DELETE RESTRICT,
    tool_call_id TEXT NOT NULL, -- provider call ID scoped by assistant_message_id
    assistant_message_id TEXT NOT NULL REFERENCES messages(id),
    tool_name TEXT NOT NULL,
    arguments_json TEXT NOT NULL CHECK (json_valid(arguments_json)),
    child_session_id TEXT REFERENCES sessions(id) ON DELETE RESTRICT,
    child_turn_id TEXT, -- logical turn in linked child session
    checkpoint_artifact_id TEXT, -- committed/verified immutable manifest pointer
    result_json TEXT CHECK (result_json IS NULL OR json_valid(result_json)),
    status TEXT NOT NULL DEFAULT 'requested'
        CHECK (status IN ('requested','running','completed','failed','cancelled','interrupted')),
    error_code TEXT,
    started_at INTEGER NOT NULL DEFAULT (unixepoch()),
    finished_at INTEGER, resolved_by TEXT, resolution_evidence TEXT, resolved_at INTEGER,
    UNIQUE (assistant_message_id, tool_call_id),
    CHECK (child_session_id IS NULL OR tool_name = 'subagent'),
    CHECK (child_turn_id IS NULL OR (child_session_id IS NOT NULL AND tool_name = 'subagent'))
);

CREATE TABLE tool_operations (
    id TEXT PRIMARY KEY,
    invocation_id TEXT NOT NULL UNIQUE REFERENCES tool_invocations(id),
    provider_ref TEXT,
    account_key TEXT,
    remote_session_id TEXT,
    continuation_key TEXT,
    batch_index INTEGER NOT NULL DEFAULT 0,
    repairs_used INTEGER NOT NULL DEFAULT 0,
    batch_paths_json TEXT CHECK (batch_paths_json IS NULL OR json_valid(batch_paths_json)),
    user_turns_before INTEGER,
    request_json TEXT CHECK (request_json IS NULL OR json_valid(request_json)),
    status TEXT NOT NULL CHECK (status IN
        ('submitting','running','downloading','committed','cancelled','failed','expired')),
    artifact_ids_json TEXT CHECK (artifact_ids_json IS NULL OR json_valid(artifact_ids_json)),
    result_json TEXT CHECK (result_json IS NULL OR json_valid(result_json)),
    remote_deleted_at INTEGER,
    last_activity_at INTEGER NOT NULL DEFAULT (unixepoch()),
    deadline_at INTEGER NOT NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
);

CREATE INDEX idx_artifacts_turn ON artifacts(workspace_id, turn_id, created_at, id);

CREATE INDEX idx_invocations_assistant ON tool_invocations(assistant_message_id);

CREATE INDEX idx_invocations_child ON tool_invocations(child_session_id, child_turn_id);

CREATE INDEX idx_invocations_run ON tool_invocations(run_id, started_at);

CREATE INDEX idx_llm_attempts_run ON llm_attempts(run_id, step);

CREATE INDEX idx_messages_tool_invocation ON messages(tool_invocation_id);

CREATE INDEX idx_messages_turn ON messages(session_id, turn_id);

CREATE UNIQUE INDEX idx_one_active_run_per_session ON agent_runs(session_id)
    WHERE status IN ('running','waiting_retry','waiting_user');

CREATE UNIQUE INDEX idx_one_invocation_per_child_turn
    ON tool_invocations(child_session_id, child_turn_id) WHERE child_turn_id IS NOT NULL;

CREATE INDEX idx_runs_next_attempt ON agent_runs(next_attempt_at)
    WHERE status = 'waiting_retry';

CREATE INDEX idx_runs_session ON agent_runs(session_id, started_at);

CREATE INDEX idx_runs_turn ON agent_runs(session_id, turn_id, resume_attempt);

CREATE INDEX idx_sessions_parent ON sessions(parent_session_id);

CREATE INDEX idx_tool_operations_open ON tool_operations(status)
    WHERE status IN ('submitting','running','downloading');

-- Task: a unit of background work that owns a root session. Timestamps are unix milliseconds
-- taken from the `Clock` port. `references_json` is an opaque JSON array of strings.
CREATE TABLE tasks (
    id TEXT PRIMARY KEY,
    owner_id TEXT NOT NULL,
    workspace_id TEXT NOT NULL,
    title TEXT NOT NULL,
    instructions TEXT NOT NULL,
    agent_id TEXT NOT NULL,
    source TEXT NOT NULL CHECK (source IN ('voice','api','chat','schedule','autoflow')),
    schedule_id TEXT REFERENCES schedules(id) ON DELETE SET NULL,
    dedupe_key TEXT,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    active_session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    followup_session_id TEXT REFERENCES sessions(id) ON DELETE SET NULL,
    latest_turn_id TEXT,
    status TEXT NOT NULL CHECK (status IN
        ('queued','running','waiting','completed','failed','cancelled','interrupted','stopped')),
    active_subagent TEXT,
    active_tool TEXT,
    progress_summary TEXT,
    output_preview TEXT,
    references_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(references_json)),
    wait_reason TEXT,
    next_attempt_at INTEGER,
    error_code TEXT,
    error_message TEXT,
    created_at INTEGER NOT NULL,
    started_at INTEGER,
    updated_at INTEGER NOT NULL,
    finished_at INTEGER
);

CREATE TABLE task_followups (
    id TEXT PRIMARY KEY,
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    text TEXT NOT NULL,
    source TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('pending','submitted','cancelled')),
    submitted_turn_id TEXT,
    created_at INTEGER NOT NULL,
    submitted_at INTEGER
);

CREATE INDEX idx_tasks_scope_created ON tasks(owner_id, workspace_id, created_at DESC);

CREATE INDEX idx_tasks_session ON tasks(session_id);

CREATE INDEX idx_tasks_status ON tasks(status);

CREATE UNIQUE INDEX idx_tasks_dedupe_active ON tasks(dedupe_key)
    WHERE dedupe_key IS NOT NULL AND status IN ('queued','running','waiting');

CREATE INDEX idx_followups_pending ON task_followups(task_id, status, created_at);

-- Schedule: a one-shot or cron trigger that notifies or spawns a Task. Timestamps are unix
-- milliseconds from the `Clock` port. `next_due_at` is NULL once nothing is left to fire.
CREATE TABLE schedules (
    id TEXT PRIMARY KEY,
    owner_id TEXT NOT NULL,
    workspace_id TEXT NOT NULL,
    title TEXT NOT NULL,
    notes TEXT,
    action_kind TEXT NOT NULL CHECK (action_kind IN ('notify_only','spawn_task')),
    agent_id TEXT,
    session_mode TEXT NOT NULL CHECK (session_mode IN ('new_session','reuse_session')),
    reused_session_id TEXT REFERENCES sessions(id) ON DELETE SET NULL,
    priority TEXT NOT NULL CHECK (priority IN ('low','medium','high')),
    references_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(references_json)),
    schedule_kind TEXT NOT NULL CHECK (schedule_kind IN ('once','cron')),
    due_at INTEGER,
    cron_expr TEXT,
    timezone TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('pending','active','paused','completed','cancelled')),
    resolution_note TEXT,
    next_due_at INTEGER,
    last_run_at INTEGER,
    last_task_id TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX idx_schedules_due ON schedules(next_due_at)
    WHERE status IN ('pending','active') AND next_due_at IS NOT NULL;

CREATE INDEX idx_schedules_scope ON schedules(owner_id, workspace_id, status, created_at DESC);
