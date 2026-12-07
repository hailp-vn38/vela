-- Sổ theo dõi thu thập: trạng thái từng video của playlist, sống qua restart và qua các session.
CREATE TABLE collection_items (
    collection_key TEXT NOT NULL,
    item_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    title TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('pending', 'saved', 'duplicate', 'no_transcript', 'failed')),
    attempts INTEGER NOT NULL DEFAULT 0,
    source_path TEXT,
    last_error TEXT,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (collection_key, item_id)
);
CREATE INDEX idx_collection_items_item ON collection_items(item_id);

-- A durable operator choice to keep a collected source out of automatic Wiki ingestion.
CREATE TABLE deferred_wiki_ingest (
    video_id TEXT PRIMARY KEY,
    source_rel_path TEXT,
    updated_at_ms INTEGER NOT NULL
);

CREATE INDEX idx_deferred_wiki_ingest_path
    ON deferred_wiki_ingest(source_rel_path);
