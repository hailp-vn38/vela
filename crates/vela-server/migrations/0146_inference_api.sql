-- Inference API: keys that let external clients call the Pool Models through /v1. A key stores
-- only the SHA-256 hex of its secret and a 12-character prefix for display. Revoked keys keep
-- their row so that past usage still carries a name.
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

CREATE INDEX inference_api_keys_hash ON inference_api_keys(key_hash);

-- API Model Alias: one short name per Pool Model, unique across the table.
CREATE TABLE inference_api_aliases (
    alias TEXT PRIMARY KEY,
    provider_id INTEGER NOT NULL UNIQUE REFERENCES providers(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL
);

-- Usage per Inference API Key, hourly. Same counters as llm_usage_hourly; metadata only.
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
