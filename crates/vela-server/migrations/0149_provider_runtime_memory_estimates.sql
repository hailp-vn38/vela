CREATE TABLE provider_runtime_memory_estimates (
    fingerprint TEXT PRIMARY KEY NOT NULL,
    adapter TEXT NOT NULL,
    peak_bytes INTEGER NOT NULL CHECK (peak_bytes > 0),
    samples INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL
);
