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

CREATE INDEX llm_usage_hourly_hour ON llm_usage_hourly(hour_start);
