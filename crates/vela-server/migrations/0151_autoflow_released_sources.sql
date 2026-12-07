-- Source đã bị cách ly rồi được Admin thả: lần thử trước thời điểm này không còn được tính.
CREATE TABLE autoflow_released_sources (
    source_rel_path TEXT PRIMARY KEY,
    released_at_ms INTEGER NOT NULL
);
