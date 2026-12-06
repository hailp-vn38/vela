use super::spec;
use crate::tools::ToolSpec;
use serde_json::json;

pub(super) fn specs() -> Vec<ToolSpec> {
    vec![
        spec(
            "wiki_tree",
            "Get the directory and file tree of `sources`, `wiki`, or the whole vault (`all`) as a compact ASCII tree plus structured JSON.",
            json!({
                "type": "object",
                "required": ["scope"],
                "properties": {
                    "scope": {"type": "string", "enum": ["all", "sources", "wiki"], "description": "Which folder tree to inspect."},
                    "sub_path": {"type": "string", "description": "Optional subfolder inside the chosen scope (e.g. 'concepts')."},
                    "max_depth": {"type": "integer", "description": "Optional maximum traversal depth."}
                }
            }),
        ),
        spec(
            "wiki_query",
            "Search `wiki` (default) or `sources` with hybrid search (full-text plus semantic, fused by rank). Returns ranked hits with path, title and snippet.",
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "Search query."},
                    "searches": {
                        "type": "array",
                        "description": "Typed sub-queries; the first one is used when `query` is omitted.",
                        "items": {
                            "type": "object",
                            "required": ["type", "query"],
                            "properties": {
                                "type": {"type": "string", "enum": ["lex", "vec", "hyde"]},
                                "query": {"type": "string"}
                            }
                        }
                    },
                    "collections": {
                        "type": "array",
                        "items": {"type": "string", "enum": ["wiki", "sources"]},
                        "description": "Collections to search; defaults to ['wiki']."
                    },
                    "filter": {"type": "object", "description": "Frontmatter equality filter: {\"key\": \"value\"}; every pair must match."},
                    "limit": {"type": "integer", "description": "Maximum number of hits (default 10)."}
                }
            }),
        ),
        spec(
            "wiki_get",
            "Retrieve one document by path (e.g. 'wiki/entities/rust.md'; a bare path is a wiki page). Supports a line window with `from_line` and `max_lines`.",
            json!({
                "type": "object",
                "required": ["file"],
                "properties": {
                    "file": {"type": "string", "description": "Vault path of the document."},
                    "from_line": {"type": "integer", "description": "1-indexed start line."},
                    "max_lines": {"type": "integer", "description": "Maximum number of lines to return."},
                    "line_numbers": {"type": "boolean", "description": "Prefix lines with their 1-indexed number."}
                }
            }),
        ),
        spec(
            "wiki_multi_get",
            "Retrieve several documents by glob pattern (e.g. 'wiki/entities/*.md') or a comma-separated list of paths.",
            json!({
                "type": "object",
                "required": ["pattern"],
                "properties": {
                    "pattern": {"type": "string", "description": "Glob pattern or comma-separated list of paths."},
                    "max_bytes": {"type": "integer", "description": "Skip files larger than N bytes (default 65536)."},
                    "max_lines": {"type": "integer", "description": "Maximum lines per file."},
                    "line_numbers": {"type": "boolean"}
                }
            }),
        ),
        spec(
            "wiki_metadata",
            "Discover the YAML frontmatter keys in use, their value types and document counts, to build accurate search filters.",
            json!({
                "type": "object",
                "properties": {
                    "collections": {"type": "array", "items": {"type": "string", "enum": ["wiki", "sources"]}},
                    "key_limit": {"type": "integer"},
                    "value_limit": {"type": "integer"}
                }
            }),
        ),
        spec(
            "wiki_status",
            "Return the number of raw sources and wiki pages and the number of resolved and unresolved [[WikiLinks]].",
            json!({"type": "object", "properties": {}}),
        ),
        spec(
            "wiki_graph_neighbors",
            "Inspect backlinks and outgoing [[WikiLinks]] of one document, or return the whole link graph when `rel_path` is omitted.",
            json!({
                "type": "object",
                "properties": {
                    "rel_path": {"type": "string", "description": "Optional document path to inspect."}
                }
            }),
        ),
        spec(
            "wiki_lint",
            "Health-check the wiki: un-ingested raw sources, broken [[WikiLinks]], orphan pages, unlinked mentions and missing frontmatter.",
            json!({"type": "object", "properties": {}}),
        ),
        spec(
            "wiki_log",
            "Read recent entries from `wiki/log.md` (mode 'read') or append one (mode 'append').",
            json!({
                "type": "object",
                "properties": {
                    "mode": {"type": "string", "enum": ["read", "append"]},
                    "limit": {"type": "integer", "description": "Entries to read when mode='read' (default 10)."},
                    "action": {"type": "string", "description": "Action label ('ingest', 'query', 'lint', 'update') when mode='append'."},
                    "title": {"type": "string", "description": "Entry title when mode='append'."},
                    "details": {"type": "array", "items": {"type": "string"}, "description": "Bullet details when mode='append'."}
                }
            }),
        ),
        spec(
            "wiki_schema",
            "Read or update `SCHEMA.md`, the file that defines the wiki's conventions, categories and workflows.",
            json!({
                "type": "object",
                "properties": {
                    "mode": {"type": "string", "enum": ["read", "write"]},
                    "content": {"type": "string", "description": "New content for `SCHEMA.md` when mode='write'."}
                }
            }),
        ),
    ]
}
