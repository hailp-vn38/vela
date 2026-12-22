-- System settings chosen on the Admin web (ADR 0173). `settings_json` holds one object per saved
-- section; a section that was never saved uses the defaults in the code. The two Device Push
-- passwords are sealed records, kept out of the JSON the Admin API returns.
CREATE TABLE system_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    settings_json TEXT NOT NULL CHECK (json_valid(settings_json)),
    broker_credential TEXT,
    client_credential TEXT,
    revision INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
INSERT INTO system_settings (id, settings_json, revision, updated_at) VALUES (1, '{}', 1, 0);
