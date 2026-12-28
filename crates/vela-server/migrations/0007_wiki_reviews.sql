-- One row per source the auto-flow ingested since reviews exist: what the wiki_reviewer found
-- when it compared the Wiki pages with that source, and whether a repair was already tried.
CREATE TABLE wiki_reviews (
    source_rel_path TEXT PRIMARY KEY,
    source_hash TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('pending', 'repair', 'passed', 'unresolved')),
    repairs INTEGER NOT NULL DEFAULT 0,
    attempts INTEGER NOT NULL DEFAULT 0,
    sections_total INTEGER,
    sections_covered INTEGER,
    findings TEXT NOT NULL DEFAULT '[]',
    updated_at_ms INTEGER NOT NULL
);
