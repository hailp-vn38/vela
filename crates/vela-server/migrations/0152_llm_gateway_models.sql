-- 0152_llm_gateway_models.sql
-- Danh mục model của LLM Gateway (crate llm-gateway sở hữu). Mỗi dòng là một model ref dạng chuẩn
-- `<mã>/<model>` không có `@account`; ref có `@account` dùng cấu hình của dòng này.
-- Chưa chuyển dữ liệu từ bảng `providers`; việc đó thuộc migration dữ liệu riêng.

CREATE TABLE IF NOT EXISTS llm_gateway_models (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    model_ref TEXT NOT NULL UNIQUE,
    vendor TEXT NOT NULL CHECK (
        vendor IN ('anthropic', 'openai_codex', 'gemini', 'github_copilot', 'muse')
    ),
    model TEXT NOT NULL CHECK (length(model) BETWEEN 1 AND 256),
    display_name TEXT NOT NULL CHECK (length(display_name) BETWEEN 1 AND 256),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    -- Mảng JSON tên capability tag (chat, vision, image, video, ...), luôn có giá trị.
    tags_json TEXT NOT NULL,
    context_limit_tokens INTEGER CHECK (context_limit_tokens IS NULL OR context_limit_tokens > 0),
    max_tokens INTEGER CHECK (max_tokens IS NULL OR max_tokens > 0),
    reasoning_effort TEXT,
    temperature_percent INTEGER CHECK (
        temperature_percent IS NULL OR temperature_percent BETWEEN 0 AND 200
    ),
    timeout_profile TEXT,
    first_byte_ms INTEGER CHECK (first_byte_ms IS NULL OR first_byte_ms > 0),
    idle_ms INTEGER CHECK (idle_ms IS NULL OR idle_ms > 0),
    max_total_ms INTEGER CHECK (max_total_ms IS NULL OR max_total_ms > 0),
    -- Tùy chọn riêng của vendor. Hiện chỉ Muse dùng: account_concurrency.
    options_json TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
