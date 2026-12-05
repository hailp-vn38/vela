-- Edge TTS uses the shared speed_percent unit (100 = natural speed) instead of a rate offset.
-- Legacy rate_percent -50..=100 maps exactly onto speed_percent 50..=200.
UPDATE providers
SET config_json = json_set(
        json_remove(config_json, '$.rate_percent'),
        '$.speed_percent',
        CAST(json_extract(config_json, '$.rate_percent') AS INTEGER) + 100
    ),
    revision = revision + 1,
    updated_at = unixepoch()
WHERE adapter = 'edge_tts'
  AND json_type(config_json, '$.rate_percent') IS NOT NULL;
