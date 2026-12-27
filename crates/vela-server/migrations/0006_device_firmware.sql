-- What each Device reported about its firmware, and the release the Admin chose for it.
-- Releases themselves are directories under data/firmware, so release_id has no foreign key.
CREATE TABLE device_firmware (
    device_row_id INTEGER PRIMARY KEY REFERENCES devices(id) ON DELETE CASCADE,
    version TEXT,
    build_id TEXT,
    board_type TEXT,
    board_name TEXT,
    updatable INTEGER NOT NULL DEFAULT 0 CHECK (updatable IN (0, 1)),
    slot_size INTEGER,
    poll_seconds INTEGER,
    reported_at INTEGER,
    release_id TEXT,
    ticket TEXT UNIQUE,
    state TEXT CHECK (state IN ('waiting', 'downloading', 'installing', 'done', 'failed')),
    attempts INTEGER NOT NULL DEFAULT 0,
    interrupted INTEGER NOT NULL DEFAULT 0,
    error TEXT,
    updated_at INTEGER,
    CHECK ((release_id IS NULL) = (state IS NULL))
);
