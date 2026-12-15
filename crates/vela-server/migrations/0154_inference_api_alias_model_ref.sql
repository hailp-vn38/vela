-- 0154_inference_api_alias_model_ref.sql
-- API Model Alias keyed by the gateway model ref. A gateway model has no `providers` row, so
-- `provider_id` becomes nullable. `model_ref` is UNIQUE and cascades from `llm_gateway_models`,
-- so deleting or renaming a model moves its alias with it. Rows that still hold only a
-- `provider_id` keep it and get a `model_ref` in the data migration.
-- SQLite cannot add a UNIQUE column or drop NOT NULL in place, so the table is rebuilt.

CREATE TABLE inference_api_aliases_next (
    alias TEXT PRIMARY KEY,
    provider_id INTEGER NULL UNIQUE REFERENCES providers(id) ON DELETE CASCADE,
    model_ref TEXT NULL UNIQUE REFERENCES llm_gateway_models(model_ref) ON DELETE CASCADE ON UPDATE CASCADE,
    created_at INTEGER NOT NULL
);

INSERT INTO inference_api_aliases_next (alias, provider_id, created_at)
SELECT alias, provider_id, created_at FROM inference_api_aliases;

DROP TABLE inference_api_aliases;

ALTER TABLE inference_api_aliases_next RENAME TO inference_api_aliases;
