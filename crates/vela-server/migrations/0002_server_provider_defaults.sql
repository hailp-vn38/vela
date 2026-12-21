-- Server provider defaults chosen on the Admin web (ADR 0171). One row per provider type; a type
-- without a row falls back to `[provider_defaults]` in the config file until that section is removed.
-- Sources mirror template_provider_bindings: a database provider, a config instance or a Gateway Model.
CREATE TABLE server_provider_defaults (
    provider_type TEXT PRIMARY KEY CHECK (provider_type IN ('vad','asr','llm','tts')),
    provider_source TEXT NOT NULL CHECK (provider_source IN ('database','config','gateway')),
    provider_id INTEGER REFERENCES providers(id) ON DELETE RESTRICT,
    config_provider_key TEXT,
    updated_at INTEGER NOT NULL,
    CHECK ((provider_source='database' AND provider_id IS NOT NULL AND config_provider_key IS NULL)
        OR (provider_source='config' AND provider_id IS NULL AND config_provider_key IS NOT NULL AND length(config_provider_key)>0)
        OR (provider_source='gateway' AND provider_type='llm' AND provider_id IS NULL AND config_provider_key IS NOT NULL AND length(config_provider_key)>0))
);
