-- Base schema for a new database. It replaces migrations 0001-0155.
CREATE TABLE agents (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    key TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    description TEXT,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
, reminders_enabled INTEGER NOT NULL DEFAULT 0
  CHECK(reminders_enabled IN (0,1)), reminder_policy_revision INTEGER NOT NULL DEFAULT 1);
CREATE TABLE agent_templates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    key TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    description TEXT,
    language TEXT NOT NULL,
    prompt TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE agent_template_assignments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    agent_id INTEGER NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    template_id INTEGER NOT NULL REFERENCES agent_templates(id) ON DELETE CASCADE,
    is_default INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0, 1)),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    created_at INTEGER NOT NULL,
    UNIQUE(agent_id, template_id)
);
CREATE TABLE mcp_servers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    key TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    transport TEXT NOT NULL DEFAULT 'streamable_http' CHECK (transport = 'streamable_http'),
    url TEXT NOT NULL,
    headers_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(headers_json)),
    auth_type TEXT NOT NULL DEFAULT 'none' CHECK (auth_type IN ('none', 'bearer', 'header')),
    auth_header_name TEXT,
    connect_timeout_ms INTEGER NOT NULL DEFAULT 5000 CHECK (connect_timeout_ms > 0),
    request_timeout_ms INTEGER NOT NULL DEFAULT 30000 CHECK (request_timeout_ms > 0),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
, credential_json TEXT
    CHECK (credential_json IS NULL OR (length(CAST(credential_json AS BLOB)) <= 8192 AND json_valid(credential_json))));
CREATE TABLE agent_mcp_bindings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    agent_id INTEGER NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    mcp_server_id INTEGER NOT NULL REFERENCES mcp_servers(id) ON DELETE CASCADE,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    required INTEGER NOT NULL DEFAULT 0 CHECK (required IN (0, 1)),
    created_at INTEGER NOT NULL,
    UNIQUE(agent_id, mcp_server_id)
);
CREATE TABLE devices (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    device_id TEXT NOT NULL UNIQUE,
    agent_id INTEGER NOT NULL REFERENCES agents(id) ON DELETE RESTRICT,
    name TEXT,
    description TEXT,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    metadata_json TEXT CHECK (metadata_json IS NULL OR json_valid(metadata_json)),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0),
    last_seen_at INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
, template_id INTEGER REFERENCES agent_templates(id) ON DELETE SET NULL, kind TEXT NOT NULL DEFAULT 'physical'
    CHECK (kind IN ('physical', 'web_assistant')), memory_mode TEXT NOT NULL DEFAULT 'off'
    CHECK (memory_mode IN ('off', 'read', 'read_write')), last_beat_at INTEGER);
CREATE TABLE history_messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id TEXT NOT NULL,
    device_id INTEGER NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
    agent_id INTEGER NOT NULL REFERENCES agents(id) ON DELETE RESTRICT,
    template_id INTEGER REFERENCES agent_templates(id) ON DELETE SET NULL,
    sequence INTEGER NOT NULL CHECK (sequence > 0),
    turn_id TEXT,
    role TEXT NOT NULL CHECK (role IN ('user', 'assistant')),
    text TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE(session_id, sequence)
);
CREATE TABLE admin_audit_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    created_at INTEGER NOT NULL,
    request_id TEXT NOT NULL,
    resource_type TEXT NOT NULL,
    resource_id INTEGER,
    action TEXT NOT NULL,
    prior_revision INTEGER,
    new_revision INTEGER,
    outcome TEXT NOT NULL,
    error_kind TEXT,
    affected_rows INTEGER
);
CREATE TABLE device_enrollments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    device_id TEXT NOT NULL,
    client_id TEXT NOT NULL,
    code TEXT NOT NULL UNIQUE CHECK (length(code) = 6 AND code NOT GLOB '*[^0-9]*'),
    challenge TEXT NOT NULL,
    metadata_json TEXT NOT NULL CHECK (json_valid(metadata_json) AND length(CAST(metadata_json AS BLOB)) <= 16384),
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'claimed', 'expired', 'cancelled')),
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL CHECK (expires_at > created_at),
    terminal_at INTEGER,
    claimed_device_id INTEGER REFERENCES devices(id) ON DELETE SET NULL,
    CHECK ((status = 'pending' AND terminal_at IS NULL AND claimed_device_id IS NULL) OR (status <> 'pending' AND terminal_at IS NOT NULL)),
    CHECK (status = 'claimed' OR claimed_device_id IS NULL)
);
CREATE TABLE providers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    key TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    type TEXT NOT NULL CHECK (type IN ('vad', 'asr', 'llm', 'tts', 'speaker')),
    adapter TEXT NOT NULL,
    config_json TEXT NOT NULL CHECK (json_valid(config_json)),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
, credential_json TEXT
    CHECK (credential_json IS NULL OR (length(CAST(credential_json AS BLOB)) <= 8192 AND json_valid(credential_json))));
CREATE TABLE agent_speaker_policies (
 agent_id INTEGER PRIMARY KEY REFERENCES agents(id) ON DELETE CASCADE,
 mode TEXT NOT NULL DEFAULT 'off' CHECK(mode IN ('off','observe','required')),
 revision INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE external_tool_observations (
 server_id INTEGER NOT NULL REFERENCES mcp_servers(id) ON DELETE CASCADE,
 original_name TEXT NOT NULL,
 description TEXT NOT NULL,
 input_schema TEXT NOT NULL,
 fingerprint TEXT NOT NULL,
 server_revision INTEGER NOT NULL,
 blocked INTEGER NOT NULL DEFAULT 0 CHECK(blocked IN (0,1)),
 revision INTEGER NOT NULL DEFAULT 1,
 observed_at INTEGER NOT NULL,
 PRIMARY KEY(server_id,original_name)
);
CREATE TABLE agent_external_tool_allowlist (
 agent_id INTEGER NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
 server_id INTEGER NOT NULL REFERENCES mcp_servers(id) ON DELETE CASCADE,
 original_name TEXT NOT NULL,
 fingerprint TEXT NOT NULL,
 allowed INTEGER NOT NULL CHECK(allowed IN (0,1)),
 sensitive INTEGER NOT NULL CHECK(sensitive IN (0,1)),
 revision INTEGER NOT NULL DEFAULT 1,
 PRIMARY KEY(agent_id,server_id,original_name)
);
CREATE TABLE speakers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    key TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    description TEXT,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE agent_speaker_candidates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    agent_id INTEGER NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    speaker_id INTEGER NOT NULL REFERENCES speakers(id) ON DELETE RESTRICT,
    created_at INTEGER NOT NULL,
    UNIQUE(agent_id, speaker_id)
);
CREATE TABLE speaker_enrollment_drafts (
    id TEXT PRIMARY KEY,
    speaker_id INTEGER NOT NULL REFERENCES speakers(id) ON DELETE CASCADE,
    embedding_space TEXT NOT NULL,
    provider_id INTEGER REFERENCES providers(id) ON DELETE SET NULL,
    provider_key TEXT NOT NULL,
    provider_revision INTEGER NOT NULL CHECK (provider_revision > 0),
    loaded_provider_revision INTEGER CHECK (loaded_provider_revision IS NULL OR loaded_provider_revision > 0),
    runtime_id TEXT NOT NULL,
    sample_rate INTEGER NOT NULL CHECK (sample_rate > 0),
    dims INTEGER CHECK (dims IS NULL OR dims > 0),
    status TEXT NOT NULL DEFAULT 'collecting' CHECK (status IN ('collecting', 'committed', 'expired')),
    committed_speaker_id INTEGER REFERENCES speakers(id) ON DELETE SET NULL,
    base_speaker_revision INTEGER NOT NULL CHECK (base_speaker_revision > 0),
    base_voiceprint_revision INTEGER CHECK (base_voiceprint_revision IS NULL OR base_voiceprint_revision > 0),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0),
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL CHECK (expires_at > created_at),
    terminal_at INTEGER, validation_status TEXT NOT NULL DEFAULT 'none', validation_revision INTEGER NOT NULL DEFAULT 0, validation_calibration_revision TEXT, validation_runtime_id TEXT, validation_provider_revision INTEGER, holdout_digest TEXT,
    CHECK ((status = 'collecting' AND terminal_at IS NULL) OR (status IN ('committed', 'expired') AND terminal_at IS NOT NULL))
);
CREATE TABLE speaker_enrollment_samples (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    draft_id TEXT NOT NULL REFERENCES speaker_enrollment_drafts(id) ON DELETE CASCADE,
    seq INTEGER NOT NULL CHECK (seq > 0),
    duration_ms INTEGER NOT NULL CHECK (duration_ms > 0),
    speech_ms INTEGER NOT NULL CHECK (speech_ms > 0),
    vector BLOB NOT NULL,
    created_at INTEGER NOT NULL, pcm_digest TEXT NOT NULL DEFAULT '',
    UNIQUE(draft_id, seq)
);
CREATE TABLE agent_speaker_template_grants (
    agent_id INTEGER NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    speaker_id INTEGER NOT NULL REFERENCES speakers(id) ON DELETE CASCADE,
    template_id INTEGER NOT NULL REFERENCES agent_templates(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (agent_id, speaker_id, template_id)
);
CREATE TABLE speaker_catalog (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    revision INTEGER NOT NULL
);
INSERT INTO speaker_catalog VALUES(1,0);
CREATE TABLE speaker_calibration_catalog (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    calibration_revision TEXT NOT NULL,
    source_digest TEXT NOT NULL,
    profiles_json TEXT NOT NULL,
    published_at INTEGER NOT NULL
);
CREATE TABLE speaker_calibration_evidence (
    calibration_revision TEXT NOT NULL,
    candidate_set_digest TEXT NOT NULL,
    candidate_set_json TEXT NOT NULL,
    report_ref TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (calibration_revision, candidate_set_digest)
);
CREATE TABLE IF NOT EXISTS "speaker_voiceprints" (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    speaker_id INTEGER NOT NULL REFERENCES speakers(id) ON DELETE CASCADE,
    embedding_space TEXT NOT NULL,
    provider_id INTEGER,
    provider_key TEXT NOT NULL DEFAULT 'builtin',
    provider_revision INTEGER NOT NULL DEFAULT 1,
    dims INTEGER NOT NULL CHECK (dims > 0),
    vector BLOB NOT NULL,
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0),
    sample_count INTEGER NOT NULL DEFAULT 1 CHECK (sample_count > 0),
    browser_validation_status TEXT NOT NULL DEFAULT 'passed'
        CHECK (browser_validation_status IN ('pending', 'passed', 'failed')),
    enrolled_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    calibration_revision TEXT NOT NULL DEFAULT '',
    UNIQUE (speaker_id, embedding_space)
);
CREATE TABLE IF NOT EXISTS "speaker_quick_captures" (
    id TEXT PRIMARY KEY,
    provider_id INTEGER,
    provider_revision INTEGER NOT NULL DEFAULT 1,
    runtime_id TEXT NOT NULL,
    embedding_space TEXT NOT NULL,
    dims INTEGER NOT NULL CHECK (dims > 0),
    vector BLOB,
    status TEXT NOT NULL CHECK (status IN ('accepted', 'committed')),
    speaker_id INTEGER REFERENCES speakers(id) ON DELETE SET NULL,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL CHECK (expires_at > created_at),
    committed_at INTEGER,
    CHECK ((status = 'accepted' AND vector IS NOT NULL
             AND speaker_id IS NULL AND committed_at IS NULL)
        OR (status = 'committed' AND vector IS NULL
             AND speaker_id IS NOT NULL AND committed_at IS NOT NULL))
);
CREATE TABLE system_mcp_grants (
 id INTEGER PRIMARY KEY CHECK(id=1),
 system_read INTEGER NOT NULL CHECK(system_read IN (0,1)),
 mcp_read INTEGER NOT NULL CHECK(mcp_read IN (0,1)),
 mcp_discover INTEGER NOT NULL DEFAULT 0 CHECK(mcp_discover IN (0,1)),
 mcp_manage_request INTEGER NOT NULL DEFAULT 0 CHECK(mcp_manage_request IN (0,1)),
 revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>0)
);
CREATE TABLE system_mcp_token_revocations (
 jti TEXT PRIMARY KEY,
 expires_at INTEGER NOT NULL
);
CREATE TABLE device_reminder_sync (
  device_row_id INTEGER PRIMARY KEY REFERENCES devices(id) ON DELETE CASCADE,
  schedule_revision INTEGER NOT NULL DEFAULT 0 CHECK(schedule_revision >= 0),
  last_acked_revision INTEGER NOT NULL DEFAULT 0 CHECK(last_acked_revision >= 0),
  last_acked_at_ms INTEGER,
  last_reported_wake_at_ms INTEGER
);
CREATE TABLE device_reminders (
  id TEXT PRIMARY KEY,
  device_row_id INTEGER NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  message TEXT NOT NULL CHECK(length(trim(message)) BETWEEN 1 AND 1024),
  due_at_ms INTEGER NOT NULL,
  timezone TEXT NOT NULL DEFAULT 'UTC',
  status TEXT NOT NULL DEFAULT 'pending'
    CHECK(status IN ('pending','completed','cancelled','expired')),
  row_revision INTEGER NOT NULL DEFAULT 1 CHECK(row_revision > 0),
  schedule_revision INTEGER NOT NULL CHECK(schedule_revision > 0),
  source TEXT NOT NULL CHECK(source IN ('voice','web','web_assistant')),
  attempts_used INTEGER NOT NULL DEFAULT 0 CHECK(attempts_used >= 0),
  next_attempt_at_ms INTEGER,
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  completed_at_ms INTEGER,
  cancelled_at_ms INTEGER
);
CREATE TABLE reminder_delivery_attempts (
  attempt_id TEXT PRIMARY KEY,
  reminder_id TEXT NOT NULL REFERENCES device_reminders(id) ON DELETE CASCADE,
  session_instance_id TEXT NOT NULL,
  status TEXT NOT NULL CHECK(status IN ('claimed','played','failed','uncertain')),
  lease_until_ms INTEGER NOT NULL,
  error_code TEXT,
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
, started_at_ms INTEGER);
CREATE TABLE reminder_mutation_keys (
  caller_namespace TEXT NOT NULL,
  request_id TEXT NOT NULL,
  operation TEXT NOT NULL,
  device_row_id INTEGER NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  payload_hash TEXT NOT NULL,
  response_json TEXT NOT NULL,
  created_at_ms INTEGER NOT NULL,
  PRIMARY KEY (caller_namespace, request_id, operation, device_row_id)
);
CREATE TABLE device_reminder_cached_items (
  device_row_id INTEGER NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  reminder_id TEXT NOT NULL REFERENCES device_reminders(id) ON DELETE CASCADE,
  snapshot_revision INTEGER NOT NULL,
  PRIMARY KEY(device_row_id, reminder_id)
);
CREATE TABLE background_settings (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    enabled INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0,1)),
    orchestrator_llm_provider TEXT,
    worker_llm_provider TEXT,
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0)
);
INSERT INTO background_settings VALUES(1,0,NULL,NULL,1);
CREATE TABLE plugin_installations (
    plugin_id TEXT PRIMARY KEY CHECK(length(plugin_id) BETWEEN 1 AND 128),
    version TEXT NOT NULL,
    package_digest TEXT NOT NULL,
    installation_digest TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('disabled','ready','error')),
    revision INTEGER NOT NULL CHECK(revision > 0),
    operations_json TEXT NOT NULL CHECK(json_valid(operations_json) AND length(operations_json) <= 65536),
    last_error_code TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE job_steps (
    job_id TEXT NOT NULL REFERENCES jobs(id),
    step_key TEXT NOT NULL,
    plan_revision INTEGER NOT NULL,
    plugin_id TEXT,
    plugin_version TEXT,
    package_digest TEXT,
    installation_digest TEXT,
    operation TEXT,
    arguments_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(arguments_json) AND length(arguments_json)<=65536),
    input_refs_json TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(input_refs_json)),
    output_schema_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(output_schema_json)),
    dependencies_json TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(dependencies_json)),
    required INTEGER NOT NULL DEFAULT 1 CHECK(required IN (0,1)),
    status TEXT NOT NULL CHECK(status IN ('pending','running','succeeded','failed','skipped','cancelled')),
    attempt INTEGER NOT NULL DEFAULT 0 CHECK(attempt IN (0,1)),
    attempt_id TEXT,
    attempt_state TEXT CHECK(attempt_state IS NULL OR attempt_state IN ('reserved','start_requested','started','finished','unknown_outcome')),
    worker_instance_id TEXT,
    started_at INTEGER,
    finished_at INTEGER,
    exit_reason TEXT,
    error_code TEXT,
    result_json TEXT CHECK(result_json IS NULL OR (json_valid(result_json) AND length(result_json)<=65536)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL, instruction TEXT NOT NULL DEFAULT '' CHECK(length(CAST(instruction AS BLOB))<=4000), agent_run_id TEXT, agent_turn_id TEXT, tool_call_id TEXT,
    PRIMARY KEY(job_id,step_key)
);
CREATE TABLE job_artifacts (
    id TEXT PRIMARY KEY,
    job_id TEXT NOT NULL REFERENCES jobs(id),
    step_key TEXT,
    relative_path TEXT NOT NULL,
    media_type TEXT NOT NULL,
    size_bytes INTEGER NOT NULL CHECK(size_bytes >= 0),
    sha256 TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    retention_until INTEGER, filename TEXT NOT NULL DEFAULT '',
    FOREIGN KEY(job_id,step_key) REFERENCES job_steps(job_id,step_key)
);
CREATE TABLE job_agent_runs (
    agent_run_id TEXT PRIMARY KEY,
    job_id TEXT NOT NULL REFERENCES jobs(id),
    parent_agent_run_id TEXT,
    fork_group_id TEXT,
    member_ordinal INTEGER,
    role TEXT NOT NULL CHECK(role IN ('orchestrator','research','document','general')),
    goal_excerpt TEXT NOT NULL CHECK(length(goal_excerpt) <= 256),
    allowed_operations_json TEXT NOT NULL CHECK(json_valid(allowed_operations_json) AND length(allowed_operations_json) <= 8192),
    status TEXT NOT NULL CHECK(status IN ('queued','running','succeeded','failed','cancelled','interrupted')),
    result_json TEXT CHECK(result_json IS NULL OR (json_valid(result_json) AND length(result_json) <= 4096)),
    error_code TEXT,
    created_at INTEGER NOT NULL,
    started_at INTEGER,
    finished_at INTEGER, session_id TEXT REFERENCES job_agent_sessions(session_id),
    UNIQUE(job_id,agent_run_id),
    UNIQUE(job_id,fork_group_id,member_ordinal),
    FOREIGN KEY(job_id,parent_agent_run_id) REFERENCES job_agent_runs(job_id,agent_run_id),
    CHECK(
      (parent_agent_run_id IS NULL AND fork_group_id IS NULL AND member_ordinal IS NULL AND role='orchestrator')
      OR (parent_agent_run_id IS NOT NULL AND fork_group_id IS NOT NULL AND member_ordinal BETWEEN 0 AND 1 AND role<>'orchestrator')
    )
);
CREATE TABLE job_agent_sessions (
    session_id TEXT PRIMARY KEY,
    job_id TEXT NOT NULL REFERENCES jobs(id),
    parent_session_id TEXT,
    agent_key TEXT NOT NULL,
    provider_route_json TEXT NOT NULL CHECK(json_valid(provider_route_json) AND length(provider_route_json) <= 4096),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE(job_id,session_id),
    FOREIGN KEY(job_id,parent_session_id) REFERENCES job_agent_sessions(job_id,session_id)
);
CREATE TABLE core_plugin_settings (
    plugin_id TEXT PRIMARY KEY,
    enabled INTEGER NOT NULL CHECK (enabled IN (0, 1)),
    revision INTEGER NOT NULL CHECK (revision > 0),
    updated_at INTEGER NOT NULL
);
INSERT INTO core_plugin_settings VALUES('core.web',1,1,0);
INSERT INTO core_plugin_settings VALUES('core.document',1,1,0);
INSERT INTO core_plugin_settings VALUES('core.data',1,1,0);
INSERT INTO core_plugin_settings VALUES('core.artifact',1,1,0);
INSERT INTO core_plugin_settings VALUES('core.knowledge',0,1,0);
INSERT INTO core_plugin_settings VALUES('core.memory',0,1,0);
INSERT INTO core_plugin_settings VALUES('core.tts',0,1,0);
INSERT INTO core_plugin_settings VALUES('core.asr',0,1,0);
INSERT INTO core_plugin_settings VALUES('core.yt_dlp',1,1,0);
CREATE TABLE plugin_configs (
    plugin_key TEXT PRIMARY KEY,
    current_revision INTEGER NOT NULL CHECK(current_revision > 0),
    updated_at INTEGER NOT NULL
);
CREATE TABLE plugin_config_versions (
    plugin_key TEXT NOT NULL REFERENCES plugin_configs(plugin_key),
    revision INTEGER NOT NULL CHECK(revision > 0),
    schema_digest TEXT NOT NULL,
    package_digest TEXT,
    public_json TEXT NOT NULL CHECK(json_valid(public_json) AND length(public_json) <= 16384),
    -- Each map value is an AES-GCM sealed reference, never plaintext.
    secrets_json TEXT NOT NULL CHECK(json_valid(secrets_json) AND length(secrets_json) <= 32768),
    created_at INTEGER NOT NULL,
    PRIMARY KEY(plugin_key,revision)
);
CREATE TABLE job_plugin_config_pins (
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    plugin_key TEXT NOT NULL,
    revision INTEGER NOT NULL,
    PRIMARY KEY(job_id,plugin_key),
    FOREIGN KEY(plugin_key,revision)
        REFERENCES plugin_config_versions(plugin_key,revision)
);
CREATE TABLE knowledge_processing_settings (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    enabled INTEGER NOT NULL DEFAULT 0 CHECK(enabled IN (0,1)),
    analysis_provider_ref TEXT,
    publication_policy TEXT NOT NULL DEFAULT 'review_all' CHECK(publication_policy IN ('review_all','auto_publish','draft_only')),
    trigger_mode TEXT NOT NULL DEFAULT 'manual' CHECK(trigger_mode IN ('manual','auto_after_import')),
    max_candidates_per_source INTEGER NOT NULL DEFAULT 5 CHECK(max_candidates_per_source BETWEEN 1 AND 5),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>0)
, execution_version INTEGER NOT NULL DEFAULT 1 CHECK(execution_version IN (1,2)));
INSERT INTO knowledge_processing_settings VALUES(1,0,NULL,'review_all','manual',5,1,1);
CREATE TABLE IF NOT EXISTS "jobs" (
    id TEXT PRIMARY KEY,
    schema_version INTEGER NOT NULL DEFAULT 1 CHECK(schema_version = 1),
    requester_scope TEXT NOT NULL,
    device_incarnation INTEGER,
    agent_incarnation INTEGER,
    request_json TEXT NOT NULL CHECK(json_valid(request_json) AND length(request_json) <= 16384),
    request_fingerprint TEXT NOT NULL,
    snapshot_json TEXT NOT NULL CHECK(json_valid(snapshot_json) AND length(snapshot_json) <= 262144),
    plugin_choices_json TEXT NOT NULL CHECK(json_valid(plugin_choices_json) AND length(plugin_choices_json) <= 131072),
    settings_revision INTEGER NOT NULL,
    budget_limit_json TEXT NOT NULL CHECK(json_valid(budget_limit_json)),
    budget_used_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(budget_used_json)),
    execution_mode TEXT NOT NULL DEFAULT 'dag_v1'
      CHECK(execution_mode IN ('dag_v1','hierarchical_v2','hierarchical_v3','plugin_operation_v3','knowledge_ingest_v3')),
    status TEXT NOT NULL CHECK(status IN ('queued','planning','running','cancelling','succeeded','partial_success','failed','cancelled')),
    plan_revision INTEGER NOT NULL DEFAULT 0,
    deadline_at INTEGER NOT NULL,
    retry_of_job_id TEXT REFERENCES jobs(id),
    idempotency_key TEXT CHECK(idempotency_key IS NULL OR length(idempotency_key) BETWEEN 1 AND 128),
    error_code TEXT,
    scheduler_seen_at INTEGER,
    result_json TEXT CHECK(result_json IS NULL OR (json_valid(result_json) AND length(result_json) <= 65536)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    CHECK((device_incarnation IS NULL AND agent_incarnation IS NULL AND requester_scope='admin:deployment') OR
          (device_incarnation IS NOT NULL AND agent_incarnation IS NOT NULL AND requester_scope<>'admin:deployment'))
);
CREATE TABLE IF NOT EXISTS "job_events" (
    job_id TEXT NOT NULL REFERENCES jobs(id),
    sequence INTEGER NOT NULL CHECK(sequence > 0),
    event_type TEXT NOT NULL CHECK(event_type IN (
      'plan_attempt','plan_rejected','plan_accepted','step_started','step_finished','job_finished',
      'llm_run_started','llm_provider_acquired','llm_request_started','llm_response_received','llm_run_finished',
      'agent_run_created','agent_run_finished','join_completed','agent_decision_accepted','agent_decision_rejected','knowledge_analysis_submitted','knowledge_proposal_changed'
    )),
    created_at INTEGER NOT NULL,
    step_key TEXT,
    payload_json TEXT NOT NULL CHECK(json_valid(payload_json) AND length(payload_json) <= 4096),
    PRIMARY KEY(job_id,sequence)
);
CREATE TABLE knowledge_proposals (
    id TEXT PRIMARY KEY,
    job_id TEXT NOT NULL,
    candidate_index INTEGER NOT NULL CHECK(candidate_index BETWEEN 0 AND 4),
    source_ref TEXT NOT NULL,
    source_sha256 TEXT NOT NULL CHECK(length(source_sha256)=64),
    wiki_id TEXT NOT NULL,
    content_sha256 TEXT NOT NULL CHECK(length(content_sha256)=64),
    size_bytes INTEGER NOT NULL CHECK(size_bytes BETWEEN 1 AND 16384),
    draft_revision INTEGER,
    canonical_base_revision INTEGER,
    policy_revision INTEGER NOT NULL,
    publication_policy TEXT NOT NULL CHECK(publication_policy IN ('review_all','auto_publish','draft_only')),
    state TEXT NOT NULL CHECK(state IN ('staging','pending_review','publishing','published','rejected','needs_reconcile')),
    reasons_json TEXT NOT NULL CHECK(json_valid(reasons_json) AND length(reasons_json)<=2048),
    evidence_json TEXT NOT NULL CHECK(json_valid(evidence_json) AND length(evidence_json)<=32768),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>0),
    actor TEXT,
    decided_at INTEGER,
    accepted_revision INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE(job_id,candidate_index)
);
CREATE TABLE job_tts_provider_pins (
    job_id TEXT PRIMARY KEY REFERENCES jobs(id) ON DELETE CASCADE,
    provider_ref TEXT NOT NULL CHECK(length(provider_ref) BETWEEN 1 AND 256),
    incarnation INTEGER NOT NULL,
    revision INTEGER NOT NULL CHECK(revision > 0),
    digest TEXT NOT NULL CHECK(length(digest) = 64)
);
CREATE TABLE job_instruction_snapshots (
    job_id TEXT NOT NULL REFERENCES jobs(id),
    profile TEXT NOT NULL CHECK(profile IN ('root','child','knowledge')),
    identity TEXT NOT NULL CHECK(length(identity)=64),
    payload_json TEXT NOT NULL CHECK(json_valid(payload_json) AND length(CAST(payload_json AS BLOB))<=262144),
    PRIMARY KEY(job_id,profile)
);
CREATE TABLE IF NOT EXISTS "job_agent_messages" (
    session_id TEXT NOT NULL REFERENCES job_agent_sessions(session_id),
    sequence INTEGER NOT NULL CHECK(sequence > 0),
    kind TEXT NOT NULL CHECK(kind IN ('system','user','assistant_text','assistant_tool_calls','tool_result')),
    payload_json TEXT NOT NULL CHECK(json_valid(payload_json) AND length(CAST(payload_json AS BLOB)) <= 4194304),
    created_at INTEGER NOT NULL,
    PRIMARY KEY(session_id,sequence)
);
CREATE TABLE job_step_knowledge (
    job_id TEXT NOT NULL,
    step_key TEXT NOT NULL,
    operation_key TEXT NOT NULL,
    command TEXT NOT NULL CHECK(command IN ('create','edit','publish')),
    request_fingerprint TEXT NOT NULL,
    wiki_id TEXT NOT NULL,
    expected_base_revision INTEGER,
    expected_draft_revision INTEGER,
    committed_revision INTEGER,
    content_sha256 TEXT NOT NULL,
    provenance_sha256 TEXT NOT NULL,
    phase TEXT NOT NULL CHECK(phase IN ('reserved','committed','unknown')),
    outcome_json TEXT CHECK(outcome_json IS NULL OR (json_valid(outcome_json) AND length(CAST(outcome_json AS BLOB))<=16384)), relative_path TEXT NOT NULL DEFAULT '' CHECK(length(CAST(relative_path AS BLOB))<=512),
    PRIMARY KEY(job_id,step_key),
    UNIQUE(job_id,operation_key),
    FOREIGN KEY(job_id,step_key) REFERENCES job_steps(job_id,step_key)
);
CREATE TABLE knowledge_draft_resolutions (
    id TEXT PRIMARY KEY,
    actor TEXT NOT NULL,
    request_id TEXT NOT NULL,
    operation_key TEXT NOT NULL,
    request_fingerprint TEXT NOT NULL,
    wiki_id TEXT NOT NULL,
    owner_job_id TEXT NOT NULL,
    action TEXT NOT NULL CHECK(action IN ('adopt','discard')),
    expected_draft_revision INTEGER NOT NULL CHECK(expected_draft_revision>0),
    expected_base_revision INTEGER,
    expected_content_sha256 TEXT NOT NULL,
    record_sha256 TEXT NOT NULL,
    relative_path TEXT NOT NULL,
    staged INTEGER NOT NULL CHECK(staged IN (0,1)),
    phase TEXT NOT NULL CHECK(phase IN ('reserved','committed','unknown')),
    outcome_json TEXT CHECK(outcome_json IS NULL OR (json_valid(outcome_json) AND length(CAST(outcome_json AS BLOB))<=16384)),
    created_at INTEGER NOT NULL,
    UNIQUE(actor,operation_key)
);
CREATE TABLE job_asr_provider_pins (
    job_id TEXT PRIMARY KEY REFERENCES jobs(id) ON DELETE CASCADE,
    provider_ref TEXT NOT NULL CHECK(length(provider_ref) BETWEEN 1 AND 256),
    incarnation INTEGER NOT NULL,
    revision INTEGER NOT NULL CHECK(revision > 0),
    digest TEXT NOT NULL CHECK(length(digest) = 64)
);
CREATE TABLE notification_settings_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0),
    web_ui_toast_enabled INTEGER NOT NULL DEFAULT 1 CHECK (web_ui_toast_enabled IN (0, 1)),
    retention_days INTEGER NOT NULL DEFAULT 30 CHECK (retention_days BETWEEN 1 AND 365),
    updated_at_ms INTEGER NOT NULL
);
INSERT INTO notification_settings_state VALUES(1,1,1,30,0);
CREATE TABLE notification_channel_configs (
    channel_kind TEXT PRIMARY KEY CHECK (channel_kind IN ('telegram', 'zalo')),
    enabled INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
    -- JSON object: Telegram {"chat_id":"...","thread_id":null}
    --              Zalo     {"recipient_id":"..."}
    target_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(target_json) AND length(target_json) <= 4096),
    -- JSON array các topic đăng ký trong tập:
    -- ["reminder_due","task_completed","task_failed","schedule_triggered","wiki_review_required","system_change_request"]
    subscribed_topics_json TEXT NOT NULL DEFAULT '["reminder_due","task_completed","task_failed"]'
        CHECK (json_valid(subscribed_topics_json) AND length(subscribed_topics_json) <= 2048),
    -- Bản ghi JSON đã mã hóa AES-GCM từ CredentialCipher::seal (không bao giờ lưu plaintext token)
    encrypted_credential TEXT CHECK (encrypted_credential IS NULL OR length(encrypted_credential) <= 8192),
    updated_at_ms INTEGER NOT NULL
);
INSERT INTO notification_channel_configs VALUES('telegram',0,'{"chat_id":"","thread_id":null}','["reminder_due","task_completed","task_failed"]',NULL,0);
INSERT INTO notification_channel_configs VALUES('zalo',0,'{"recipient_id":""}','["reminder_due","task_completed","task_failed"]',NULL,0);
CREATE TABLE notifications_inbox (
    id TEXT PRIMARY KEY,
    dedup_key TEXT UNIQUE,
    topic TEXT NOT NULL CHECK (topic IN (
        'reminder_due',
        'task_completed',
        'task_failed',
        'schedule_triggered',
        'wiki_review_required',
        'system_change_request'
    )),
    severity TEXT NOT NULL CHECK (severity IN ('info', 'success', 'warning', 'error')),
    title TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 512),
    body TEXT NOT NULL CHECK (length(body) <= 8192),
    source_kind TEXT CHECK (source_kind IS NULL OR source_kind IN ('job', 'schedule', 'wiki', 'system')),
    source_id TEXT CHECK (source_id IS NULL OR length(source_id) <= 256),
    -- JSON object chứa thông tin mở rộng (ví dụ danh sách artifacts tóm tắt: id, name, kind, download_url)
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(metadata_json) AND length(metadata_json) <= 16384),
    is_read INTEGER NOT NULL DEFAULT 0 CHECK (is_read IN (0, 1)),
    read_at_ms INTEGER,
    created_at_ms INTEGER NOT NULL
);
CREATE TABLE notification_outbox (
    id TEXT PRIMARY KEY,
    notification_id TEXT NOT NULL REFERENCES notifications_inbox(id) ON DELETE CASCADE,
    channel_kind TEXT NOT NULL CHECK (channel_kind IN ('telegram', 'zalo')),
    status TEXT NOT NULL CHECK (status IN ('pending', 'sending', 'sent', 'failed')),
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    max_attempts INTEGER NOT NULL DEFAULT 4 CHECK (max_attempts BETWEEN 1 AND 10),
    next_attempt_at_ms INTEGER NOT NULL,
    last_error_code TEXT CHECK (last_error_code IS NULL OR length(last_error_code) <= 128),
    external_message_id TEXT CHECK (external_message_id IS NULL OR length(external_message_id) <= 256),
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    UNIQUE (notification_id, channel_kind)
);
CREATE TABLE IF NOT EXISTS "llm_gateway_accounts" (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_key TEXT NOT NULL UNIQUE CHECK (length(account_key) BETWEEN 3 AND 128),
    vendor TEXT NOT NULL CHECK (
        vendor IN ('anthropic', 'openai_codex', 'gemini', 'github_copilot', 'muse')
    ),
    label TEXT NOT NULL CHECK (length(label) BETWEEN 1 AND 256),
    account_email TEXT CHECK (account_email IS NULL OR length(account_email) <= 320),
    credential_json TEXT NOT NULL CHECK (length(credential_json) <= 65536),
    expires_at INTEGER,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    priority INTEGER NOT NULL DEFAULT 100 CHECK (priority BETWEEN 0 AND 10000),
    status TEXT NOT NULL DEFAULT 'active' CHECK (
        status IN ('active', 'expired', 'reauth_required', 'disabled')
    ),
    last_error TEXT CHECK (last_error IS NULL OR length(last_error) <= 1024),
    last_refreshed_at INTEGER,
    last_used_at INTEGER,
    created_at INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE wiki_conversations (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
);
CREATE TABLE wiki_conversation_messages (
    id TEXT PRIMARY KEY NOT NULL,
    conversation_id TEXT NOT NULL REFERENCES wiki_conversations(id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('user', 'assistant')),
    content TEXT NOT NULL,
    content_truncated INTEGER NOT NULL DEFAULT 0 CHECK (content_truncated IN (0, 1)),
    status TEXT NOT NULL CHECK (status IN ('running', 'done', 'stopped', 'failed', 'interrupted')),
    error_code TEXT,
    pinned_paths_json TEXT,
    tools_json TEXT,
    citations_json TEXT,
    graph_json TEXT,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    UNIQUE (conversation_id, seq)
);
CREATE TABLE admin_auth (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    password_login_enabled INTEGER NOT NULL DEFAULT 1 CHECK (password_login_enabled IN (0, 1)),
    password_hash TEXT NOT NULL DEFAULT '',
    must_change_password INTEGER NOT NULL DEFAULT 0 CHECK (must_change_password IN (0, 1)),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
    updated_at INTEGER NOT NULL DEFAULT 0
);
INSERT INTO admin_auth VALUES(1,1,'',0,1,0);
CREATE TABLE llm_usage_hourly (
    provider_key        TEXT    NOT NULL,
    provider_id         INTEGER,
    model               TEXT    NOT NULL,
    source              TEXT    NOT NULL,
    hour_start          INTEGER NOT NULL,
    requests            INTEGER NOT NULL DEFAULT 0,
    failed_requests     INTEGER NOT NULL DEFAULT 0,
    usage_unknown       INTEGER NOT NULL DEFAULT 0,
    input_tokens        INTEGER NOT NULL DEFAULT 0,
    output_tokens       INTEGER NOT NULL DEFAULT 0,
    cached_input_tokens INTEGER NOT NULL DEFAULT 0,
    reasoning_tokens    INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (provider_key, model, source, hour_start)
) WITHOUT ROWID;
CREATE TABLE inference_api_keys (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    key_prefix TEXT NOT NULL,
    key_hash TEXT NOT NULL UNIQUE,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    last_used_at INTEGER,
    revoked_at INTEGER
);
CREATE TABLE inference_api_usage_hourly (
    api_key_id INTEGER NOT NULL REFERENCES inference_api_keys(id),
    model_id TEXT NOT NULL,
    hour_start INTEGER NOT NULL,
    requests INTEGER NOT NULL DEFAULT 0,
    failures INTEGER NOT NULL DEFAULT 0,
    unknown_usage INTEGER NOT NULL DEFAULT 0,
    input_tokens INTEGER NOT NULL DEFAULT 0,
    output_tokens INTEGER NOT NULL DEFAULT 0,
    cached_input_tokens INTEGER NOT NULL DEFAULT 0,
    reasoning_tokens INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (api_key_id, model_id, hour_start)
) WITHOUT ROWID;
CREATE TABLE crawl_flows (
    id TEXT PRIMARY KEY,
    definition_json TEXT,
    origin TEXT NOT NULL CHECK (origin IN ('builtin', 'user')),
    enabled INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
    enabled_at INTEGER,
    credential TEXT,
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    CHECK ((origin = 'builtin' AND definition_json IS NULL)
        OR (origin = 'user' AND definition_json IS NOT NULL))
);
CREATE TABLE crawl_sessions (
    flow_id TEXT PRIMARY KEY REFERENCES crawl_flows(id) ON DELETE CASCADE,
    sealed_jar TEXT NOT NULL,
    captured_at INTEGER NOT NULL,
    expires_at INTEGER,
    state TEXT NOT NULL DEFAULT 'ready'
);
CREATE TABLE crawl_pages (
    flow_id TEXT NOT NULL REFERENCES crawl_flows(id) ON DELETE CASCADE,
    url TEXT NOT NULL,
    etag TEXT,
    last_modified TEXT,
    content_hash BLOB,
    links_json TEXT NOT NULL DEFAULT '[]',
    wiki_path TEXT,
    last_seen_at INTEGER NOT NULL,
    PRIMARY KEY (flow_id, url)
) WITHOUT ROWID;
CREATE TABLE crawl_runs (
    id TEXT PRIMARY KEY,
    flow_id TEXT NOT NULL REFERENCES crawl_flows(id) ON DELETE CASCADE,
    "trigger" TEXT NOT NULL CHECK ("trigger" IN ('schedule', 'manual')),
    status TEXT NOT NULL CHECK (status IN (
        'queued', 'running', 'finished', 'interrupted', 'needs_login', 'needs_credential'
    )),
    queued_at INTEGER NOT NULL,
    started_at INTEGER,
    finished_at INTEGER,
    stop_reason TEXT,
    changed INTEGER NOT NULL DEFAULT 0,
    unchanged INTEGER NOT NULL DEFAULT 0,
    failed INTEGER NOT NULL DEFAULT 0,
    error TEXT
);
CREATE TABLE provider_runtime_memory_estimates (
    fingerprint TEXT PRIMARY KEY NOT NULL,
    adapter TEXT NOT NULL,
    peak_bytes INTEGER NOT NULL CHECK (peak_bytes > 0),
    samples INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL
);
CREATE TABLE collection_items (
    collection_key TEXT NOT NULL,
    item_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    title TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('pending', 'saved', 'duplicate', 'no_transcript', 'failed')),
    attempts INTEGER NOT NULL DEFAULT 0,
    source_path TEXT,
    last_error TEXT,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (collection_key, item_id)
);
CREATE TABLE deferred_wiki_ingest (
    video_id TEXT PRIMARY KEY,
    source_rel_path TEXT,
    updated_at_ms INTEGER NOT NULL
);
CREATE TABLE autoflow_released_sources (
    source_rel_path TEXT PRIMARY KEY,
    released_at_ms INTEGER NOT NULL
);
CREATE TABLE llm_gateway_models (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    model_ref TEXT NOT NULL UNIQUE,
    vendor TEXT NOT NULL CHECK (
        vendor IN ('anthropic', 'openai_codex', 'gemini', 'github_copilot', 'muse')
    ),
    model TEXT NOT NULL CHECK (length(model) BETWEEN 1 AND 256),
    display_name TEXT NOT NULL CHECK (length(display_name) BETWEEN 1 AND 256),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    -- Mảng JSON tên capability tag (chat, vision, image, video, ...), luôn có giá trị.
    tags_json TEXT NOT NULL,
    context_limit_tokens INTEGER CHECK (context_limit_tokens IS NULL OR context_limit_tokens > 0),
    max_tokens INTEGER CHECK (max_tokens IS NULL OR max_tokens > 0),
    reasoning_effort TEXT,
    temperature_percent INTEGER CHECK (
        temperature_percent IS NULL OR temperature_percent BETWEEN 0 AND 200
    ),
    timeout_profile TEXT,
    first_byte_ms INTEGER CHECK (first_byte_ms IS NULL OR first_byte_ms > 0),
    idle_ms INTEGER CHECK (idle_ms IS NULL OR idle_ms > 0),
    max_total_ms INTEGER CHECK (max_total_ms IS NULL OR max_total_ms > 0),
    -- Tùy chọn riêng của vendor. Hiện chỉ Muse dùng: account_concurrency.
    options_json TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE template_provider_bindings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    template_id INTEGER NOT NULL REFERENCES agent_templates(id) ON DELETE CASCADE,
    provider_type TEXT NOT NULL CHECK (provider_type IN ('vad','asr','llm','tts','speaker')),
    provider_source TEXT NOT NULL DEFAULT 'database' CHECK (provider_source IN ('database','gateway')),
    provider_id INTEGER REFERENCES providers(id) ON DELETE RESTRICT,
    gateway_model_ref TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE(template_id,provider_type),
    CHECK ((provider_source='database' AND provider_id IS NOT NULL AND gateway_model_ref IS NULL)
        OR (provider_source='gateway' AND provider_type='llm' AND provider_id IS NULL AND gateway_model_ref IS NOT NULL AND length(gateway_model_ref)>0))
);
-- Server provider defaults chosen on the Admin web (ADR 0171): one per provider type, a database
-- provider or, for llm, a Gateway Model.
CREATE TABLE server_provider_defaults (
    provider_type TEXT PRIMARY KEY CHECK (provider_type IN ('vad','asr','llm','tts')),
    provider_source TEXT NOT NULL CHECK (provider_source IN ('database','gateway')),
    provider_id INTEGER REFERENCES providers(id) ON DELETE RESTRICT,
    gateway_model_ref TEXT,
    updated_at INTEGER NOT NULL,
    CHECK ((provider_source='database' AND provider_id IS NOT NULL AND gateway_model_ref IS NULL)
        OR (provider_source='gateway' AND provider_type='llm' AND provider_id IS NULL AND gateway_model_ref IS NOT NULL AND length(gateway_model_ref)>0))
);
CREATE TABLE IF NOT EXISTS "inference_api_aliases" (
    alias TEXT PRIMARY KEY,
    provider_id INTEGER NULL UNIQUE REFERENCES providers(id) ON DELETE CASCADE,
    model_ref TEXT NULL UNIQUE REFERENCES llm_gateway_models(model_ref) ON DELETE CASCADE ON UPDATE CASCADE,
    created_at INTEGER NOT NULL
);
CREATE TRIGGER job_steps_contract_immutable BEFORE UPDATE ON job_steps
WHEN NEW.job_id IS NOT OLD.job_id OR NEW.step_key IS NOT OLD.step_key
 OR NEW.plan_revision IS NOT OLD.plan_revision OR NEW.plugin_id IS NOT OLD.plugin_id
 OR NEW.plugin_version IS NOT OLD.plugin_version OR NEW.package_digest IS NOT OLD.package_digest
 OR NEW.installation_digest IS NOT OLD.installation_digest OR NEW.operation IS NOT OLD.operation
 OR NEW.arguments_json IS NOT OLD.arguments_json OR NEW.input_refs_json IS NOT OLD.input_refs_json
 OR NEW.output_schema_json IS NOT OLD.output_schema_json OR NEW.dependencies_json IS NOT OLD.dependencies_json
 OR NEW.required IS NOT OLD.required OR NEW.instruction IS NOT OLD.instruction
 OR NEW.agent_run_id IS NOT OLD.agent_run_id OR NEW.agent_turn_id IS NOT OLD.agent_turn_id
BEGIN SELECT RAISE(ABORT,'job_step_contract_immutable'); END;
CREATE TRIGGER job_agent_run_contract_immutable BEFORE UPDATE ON job_agent_runs
WHEN NEW.agent_run_id IS NOT OLD.agent_run_id OR NEW.job_id IS NOT OLD.job_id
 OR NEW.parent_agent_run_id IS NOT OLD.parent_agent_run_id OR NEW.fork_group_id IS NOT OLD.fork_group_id
 OR NEW.member_ordinal IS NOT OLD.member_ordinal OR NEW.role IS NOT OLD.role
 OR NEW.goal_excerpt IS NOT OLD.goal_excerpt OR NEW.allowed_operations_json IS NOT OLD.allowed_operations_json
 OR NEW.created_at IS NOT OLD.created_at
 OR (OLD.session_id IS NOT NULL AND NEW.session_id IS NOT OLD.session_id)
BEGIN SELECT RAISE(ABORT,'agent_run_contract_immutable'); END;
CREATE TRIGGER job_agent_session_contract_immutable BEFORE UPDATE ON job_agent_sessions
WHEN NEW.session_id IS NOT OLD.session_id OR NEW.job_id IS NOT OLD.job_id
 OR NEW.parent_session_id IS NOT OLD.parent_session_id OR NEW.agent_key IS NOT OLD.agent_key
 OR NEW.provider_route_json IS NOT OLD.provider_route_json OR NEW.created_at IS NOT OLD.created_at
BEGIN SELECT RAISE(ABORT,'agent_session_contract_immutable'); END;
CREATE TRIGGER job_agent_run_session_owner BEFORE UPDATE OF session_id ON job_agent_runs
WHEN NEW.session_id IS NOT NULL AND NOT EXISTS (
 SELECT 1 FROM job_agent_sessions s WHERE s.job_id=NEW.job_id AND s.session_id=NEW.session_id
 AND s.agent_key=NEW.role AND (
  (NEW.parent_agent_run_id IS NULL AND s.parent_session_id IS NULL) OR
  EXISTS (SELECT 1 FROM job_agent_runs p WHERE p.job_id=NEW.job_id
    AND p.agent_run_id=NEW.parent_agent_run_id AND p.session_id=s.parent_session_id)
 ))
BEGIN SELECT RAISE(ABORT,'agent_session_owner'); END;
CREATE TRIGGER job_agent_run_session_insert_owner BEFORE INSERT ON job_agent_runs
WHEN NEW.session_id IS NOT NULL AND NOT EXISTS (
 SELECT 1 FROM job_agent_sessions s WHERE s.job_id=NEW.job_id AND s.session_id=NEW.session_id
 AND s.agent_key=NEW.role AND (
  (NEW.parent_agent_run_id IS NULL AND s.parent_session_id IS NULL) OR
  EXISTS (SELECT 1 FROM job_agent_runs p WHERE p.job_id=NEW.job_id
    AND p.agent_run_id=NEW.parent_agent_run_id AND p.session_id=s.parent_session_id)
 ))
BEGIN SELECT RAISE(ABORT,'agent_session_owner'); END;
CREATE TRIGGER jobs_terminal_immutable BEFORE UPDATE OF
    id,schema_version,requester_scope,device_incarnation,agent_incarnation,
    request_json,request_fingerprint,snapshot_json,plugin_choices_json,
    settings_revision,budget_limit_json,budget_used_json,execution_mode,status,
    plan_revision,deadline_at,idempotency_key,error_code,scheduler_seen_at,
    result_json,created_at,updated_at
ON jobs
WHEN OLD.status IN ('succeeded','partial_success','failed','cancelled')
BEGIN SELECT RAISE(ABORT,'job_terminal'); END;
CREATE TRIGGER jobs_contract_immutable BEFORE UPDATE ON jobs
WHEN NEW.requester_scope IS NOT OLD.requester_scope OR NEW.device_incarnation IS NOT OLD.device_incarnation
 OR NEW.agent_incarnation IS NOT OLD.agent_incarnation OR NEW.request_json IS NOT OLD.request_json
 OR NEW.request_fingerprint IS NOT OLD.request_fingerprint OR NEW.snapshot_json IS NOT OLD.snapshot_json
 OR NEW.plugin_choices_json IS NOT OLD.plugin_choices_json OR NEW.settings_revision IS NOT OLD.settings_revision
 OR NEW.budget_limit_json IS NOT OLD.budget_limit_json OR NEW.deadline_at IS NOT OLD.deadline_at
 OR NEW.idempotency_key IS NOT OLD.idempotency_key
 OR (NEW.retry_of_job_id IS NOT OLD.retry_of_job_id AND NEW.retry_of_job_id IS NOT NULL)
 OR NEW.execution_mode IS NOT OLD.execution_mode
BEGIN SELECT RAISE(ABORT,'job_contract_immutable'); END;
CREATE TRIGGER knowledge_proposal_final BEFORE UPDATE ON knowledge_proposals
WHEN OLD.state IN ('published','rejected')
BEGIN SELECT RAISE(ABORT,'proposal_terminal'); END;
CREATE TRIGGER job_instruction_snapshot_immutable BEFORE UPDATE ON job_instruction_snapshots
BEGIN SELECT RAISE(ABORT,'job_instruction_immutable'); END;
CREATE TRIGGER job_agent_message_immutable BEFORE UPDATE ON job_agent_messages
BEGIN SELECT RAISE(ABORT,'agent_message_immutable'); END;
CREATE TRIGGER job_agent_message_output_limit BEFORE INSERT ON job_agent_messages
WHEN length(CAST(NEW.payload_json AS BLOB)) > COALESCE((
    SELECT MIN(json_extract(i.payload_json,'$.output_limits.message_bytes'))
    FROM job_agent_sessions s JOIN job_instruction_snapshots i ON i.job_id=s.job_id
    WHERE s.session_id=NEW.session_id
),32768)
BEGIN SELECT RAISE(ABORT,'agent_message_capacity'); END;
CREATE TRIGGER job_step_native_call_immutable BEFORE UPDATE OF tool_call_id ON job_steps
WHEN NEW.tool_call_id IS NOT OLD.tool_call_id
BEGIN SELECT RAISE(ABORT,'job_step_call_immutable'); END;
CREATE TRIGGER knowledge_resolution_contract_immutable BEFORE UPDATE ON knowledge_draft_resolutions
WHEN NEW.id IS NOT OLD.id OR NEW.actor IS NOT OLD.actor OR NEW.request_id IS NOT OLD.request_id
 OR NEW.operation_key IS NOT OLD.operation_key OR NEW.request_fingerprint IS NOT OLD.request_fingerprint
 OR NEW.wiki_id IS NOT OLD.wiki_id OR NEW.owner_job_id IS NOT OLD.owner_job_id OR NEW.action IS NOT OLD.action
 OR NEW.expected_draft_revision IS NOT OLD.expected_draft_revision OR NEW.expected_base_revision IS NOT OLD.expected_base_revision
 OR NEW.expected_content_sha256 IS NOT OLD.expected_content_sha256 OR NEW.record_sha256 IS NOT OLD.record_sha256
 OR NEW.relative_path IS NOT OLD.relative_path OR NEW.staged IS NOT OLD.staged OR NEW.created_at IS NOT OLD.created_at
 OR (OLD.phase='committed' AND (NEW.phase IS NOT OLD.phase OR NEW.outcome_json IS NOT OLD.outcome_json))
BEGIN SELECT RAISE(ABORT,'knowledge_resolution_immutable'); END;
CREATE UNIQUE INDEX idx_agent_one_default_template
ON agent_template_assignments(agent_id)
WHERE is_default = 1 AND enabled = 1;
CREATE INDEX idx_devices_agent_id ON devices(agent_id);
CREATE INDEX idx_history_messages_session_id ON history_messages(session_id);
CREATE INDEX idx_history_messages_created_at ON history_messages(created_at);
CREATE INDEX idx_admin_audit_events_created_at ON admin_audit_events(created_at);
CREATE INDEX idx_history_messages_device_time
ON history_messages(device_id, created_at DESC);
CREATE INDEX idx_history_messages_agent_time
ON history_messages(agent_id, created_at DESC);
CREATE INDEX idx_history_messages_template_time
ON history_messages(template_id, created_at DESC);
CREATE INDEX idx_history_messages_session_turn
ON history_messages(session_id, turn_id);
CREATE INDEX idx_devices_template_id ON devices(template_id);
CREATE UNIQUE INDEX device_enrollments_one_pending_device ON device_enrollments(device_id) WHERE status = 'pending';
CREATE INDEX device_enrollments_pending_expiry ON device_enrollments(expires_at, id) WHERE status = 'pending';
CREATE INDEX device_enrollments_terminal_retention ON device_enrollments(terminal_at, id) WHERE status <> 'pending';
CREATE INDEX agent_speaker_candidates_agent ON agent_speaker_candidates(agent_id, speaker_id);
CREATE INDEX speaker_enrollment_drafts_speaker ON speaker_enrollment_drafts(speaker_id, status);
CREATE INDEX speaker_enrollment_drafts_expiry ON speaker_enrollment_drafts(expires_at, id) WHERE terminal_at IS NULL;
CREATE INDEX speaker_enrollment_drafts_terminal ON speaker_enrollment_drafts(terminal_at, id) WHERE status = 'committed';
CREATE INDEX agent_speaker_template_grants_reverse
    ON agent_speaker_template_grants(speaker_id, agent_id, template_id);
CREATE INDEX speaker_voiceprints_space
    ON speaker_voiceprints(embedding_space, speaker_id);
CREATE INDEX idx_speaker_quick_captures_expiry
    ON speaker_quick_captures(status, expires_at);
CREATE UNIQUE INDEX ux_devices_single_web_assistant ON devices(kind) WHERE kind='web_assistant';
CREATE INDEX idx_device_reminders_due
  ON device_reminders(status, due_at_ms, next_attempt_at_ms, device_row_id);
CREATE INDEX idx_device_reminders_device
  ON device_reminders(device_row_id, status, due_at_ms);
CREATE INDEX idx_reminder_attempt_lease
  ON reminder_delivery_attempts(status, lease_until_ms);
CREATE INDEX idx_reminder_mutation_retention ON reminder_mutation_keys(created_at_ms);
CREATE INDEX job_steps_status ON job_steps(job_id,status);
CREATE UNIQUE INDEX job_agent_one_root ON job_agent_runs(job_id) WHERE parent_agent_run_id IS NULL;
CREATE INDEX job_agent_children ON job_agent_runs(job_id,fork_group_id,member_ordinal);
CREATE INDEX job_agent_session_parent ON job_agent_sessions(job_id,parent_session_id);
CREATE INDEX job_agent_runs_session ON job_agent_runs(job_id,session_id);
CREATE UNIQUE INDEX job_agent_session_single_runner ON job_agent_runs(session_id)
WHERE session_id IS NOT NULL AND status IN ('queued','running');
CREATE INDEX job_plugin_config_pins_config ON job_plugin_config_pins(plugin_key,revision);
CREATE UNIQUE INDEX jobs_idempotency ON jobs(requester_scope,idempotency_key) WHERE idempotency_key IS NOT NULL;
CREATE INDEX jobs_queue ON jobs(status,created_at,id);
CREATE INDEX jobs_requester ON jobs(requester_scope,created_at);
CREATE UNIQUE INDEX job_join_once ON job_events(job_id,json_extract(payload_json,'$.fork_group_id')) WHERE event_type='join_completed';
CREATE UNIQUE INDEX knowledge_proposal_target ON knowledge_proposals(wiki_id)
    WHERE state IN ('staging','pending_review','publishing','needs_reconcile');
CREATE INDEX knowledge_proposal_queue ON knowledge_proposals(state,id);
CREATE UNIQUE INDEX job_step_legacy_turn ON job_steps(job_id,agent_turn_id) WHERE agent_turn_id IS NOT NULL AND tool_call_id IS NULL;
CREATE UNIQUE INDEX job_step_native_call ON job_steps(job_id,agent_turn_id,tool_call_id) WHERE tool_call_id IS NOT NULL;
CREATE INDEX knowledge_resolution_owner ON knowledge_draft_resolutions(owner_job_id,wiki_id,phase);
CREATE INDEX idx_notifications_inbox_created ON notifications_inbox (created_at_ms DESC, id DESC);
CREATE INDEX idx_notifications_inbox_unread ON notifications_inbox (is_read, created_at_ms DESC);
CREATE INDEX idx_notification_outbox_due ON notification_outbox (status, next_attempt_at_ms)
    WHERE status IN ('pending', 'sending');
CREATE INDEX idx_llm_gateway_accounts_vendor_enabled
    ON llm_gateway_accounts (vendor, enabled, priority ASC, id ASC);
CREATE INDEX idx_wiki_conversation_messages_sequence
    ON wiki_conversation_messages(conversation_id, seq);
CREATE UNIQUE INDEX idx_wiki_conversation_messages_one_running
    ON wiki_conversation_messages(conversation_id)
    WHERE status = 'running';
CREATE INDEX llm_usage_hourly_hour ON llm_usage_hourly(hour_start);
CREATE INDEX inference_api_keys_hash ON inference_api_keys(key_hash);
CREATE INDEX crawl_pages_by_flow_seen ON crawl_pages(flow_id, last_seen_at);
CREATE INDEX crawl_runs_by_flow_queued ON crawl_runs(flow_id, queued_at DESC);
CREATE INDEX idx_collection_items_item ON collection_items(item_id);
CREATE INDEX idx_deferred_wiki_ingest_path
    ON deferred_wiki_ingest(source_rel_path);
