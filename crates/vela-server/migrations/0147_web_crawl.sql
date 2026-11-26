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

CREATE INDEX crawl_pages_by_flow_seen ON crawl_pages(flow_id, last_seen_at);
CREATE INDEX crawl_runs_by_flow_queued ON crawl_runs(flow_id, queued_at DESC);
