-- Providers live only in the database, and the server provider defaults are chosen on the Admin
-- web (ADR 0171). One default per provider type: a database provider, or a Gateway Model for llm.
CREATE TABLE server_provider_defaults (
    provider_type TEXT PRIMARY KEY CHECK (provider_type IN ('vad','asr','llm','tts')),
    provider_source TEXT NOT NULL CHECK (provider_source IN ('database','gateway')),
    provider_id INTEGER REFERENCES providers(id) ON DELETE RESTRICT,
    config_provider_key TEXT,
    updated_at INTEGER NOT NULL,
    CHECK ((provider_source='database' AND provider_id IS NOT NULL AND config_provider_key IS NULL)
        OR (provider_source='gateway' AND provider_type='llm' AND provider_id IS NULL AND config_provider_key IS NOT NULL AND length(config_provider_key)>0))
);

-- The config file no longer declares provider instances, so stored references to them are
-- removed. A Template slot left empty uses the server default.
DELETE FROM template_provider_bindings WHERE provider_source = 'config';
UPDATE background_settings SET orchestrator_llm_provider = NULL WHERE orchestrator_llm_provider LIKE 'config:%';
UPDATE background_settings SET worker_llm_provider = NULL WHERE worker_llm_provider LIKE 'config:%';
UPDATE knowledge_processing_settings SET analysis_provider_ref = NULL WHERE analysis_provider_ref LIKE 'config:%';
