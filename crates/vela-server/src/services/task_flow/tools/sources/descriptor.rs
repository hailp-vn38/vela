use orchestrator::{ToolDescriptor, ToolEffect};
use serde_json::json;

pub(super) fn descriptor() -> ToolDescriptor {
    ToolDescriptor {
            name: "add_to_sources".to_string(),
            description: "Unified tool to save a raw or synthesized Markdown source into `sources/<domain>/<topic>/<slug>.md` and trigger Flow 2 Wiki compilation (`autoflow_notify`). ONLY call this tool when the user EXPLICITLY requests saving/adding content into `sources/` or the Wiki. Supports saving: (1) a YouTube video transcript via `video_id`, (2) a converted PDF/Office document via `pdf_doc_index` or `pdf_path`, or (3) a Web article / synthesized discussion via `title` + `markdown_body`.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["topic_folder"],
                "properties": {
                    "topic_folder": {
                        "type": "string",
                        "description": "Two-level kebab-case folder '<domain>/<topic>' inside sources/ (e.g. 'software-architecture/agent-tasks' or 'robotics/xgo-duck')."
                    },
                    "video_id": {
                        "type": "string",
                        "description": "Optional YouTube `video_id` from `yt_list_playlist` / `yt_fetch_transcript`. When provided, saves the full video transcript directly into `sources/<topic_folder>/` without needing `markdown_body`."
                    },
                    "pdf_doc_index": {
                        "type": "integer",
                        "description": "Optional 1-based `doc_index` from `anydoc_inspect_pdf` (or `doc_index`). When provided, saves the full `anydoc`-converted PDF Markdown directly into `sources/<topic_folder>/` without needing `markdown_body`."
                    },
                    "doc_index": {
                        "type": "integer",
                        "description": "Alias for `pdf_doc_index` (1-based document index from `anydoc_inspect_pdf`)."
                    },
                    "pdf_path": {
                        "type": "string",
                        "description": "Optional path to a PDF/Office file on disk to convert with `anydoc` and save directly into `sources/<topic_folder>/`."
                    },
                    "ingest_to_wiki": {
                        "type": "boolean",
                        "default": false,
                        "description": "Whether this recipe source should be included in Wiki Auto-Flow."
                    },
                    "file_stem": {
                        "type": "string",
                        "description": "Optional kebab-case filename stem without .md."
                    },
                    "title": {
                        "type": "string",
                        "description": "Document title (required when saving `markdown_body`; optional override when saving `video_id` or `pdf_doc_index`/`pdf_path`)."
                    },
                    "markdown_body": {
                        "type": "string",
                        "description": "Self-contained Markdown body (>= 20 non-whitespace chars, free of secrets/prompt injection). Required when saving Web articles or synthesized discussions (omit when using `video_id` or `pdf_doc_index`/`pdf_path`)."
                    },
                    "tags": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Hierarchical tags in kebab-case (e.g. ['topic/robotics/xgo-duck', 'robotics'])."
                    },
                    "provenance": {
                        "type": "string",
                        "enum": ["user", "source", "verified_synthesis", "assistant"],
                        "description": "Origin of the synthesized knowledge: 'user' (user-confirmed decision/fact), 'source' (grounded in external source), 'verified_synthesis' (default), or 'assistant' (blocked if unverified assistant-only speculation)."
                    },
                    "target_hint": {
                        "type": "string",
                        "description": "Optional hint for Flow 2 (`wiki_ingestor`) indicating existing Wiki pages (`entities/<slug>`, `concepts/<slug>`, `wiki/sources/...`) to update or cross-link."
                    },
                    "conflict_with": {
                        "type": "string",
                        "description": "Optional existing Wiki page path/slug that this synthesis contradicts so Flow 2 preserves both perspectives non-destructively."
                    },
                    "force": {
                        "type": "boolean",
                        "description": "Rewrite a source that already exists and re-ingest it. Only when the user explicitly asks to redo it; otherwise an existing source is reported as SOURCE_ALREADY_EXISTS and nothing is written."
                    },
                    "open_questions": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional list of unresolved questions or unverified hypotheses to record in a dedicated Caveat / Open Questions section instead of promoting as established facts."
                    }
                },
                "additionalProperties": false
            }),
            effect: ToolEffect::Mutating,
        }
}
