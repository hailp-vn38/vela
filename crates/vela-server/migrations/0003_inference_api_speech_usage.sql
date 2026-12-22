-- Characters sent to speech synthesis through `/v1/audio/speech`. Speech has no token counts.
ALTER TABLE inference_api_usage_hourly ADD COLUMN input_characters INTEGER NOT NULL DEFAULT 0;
