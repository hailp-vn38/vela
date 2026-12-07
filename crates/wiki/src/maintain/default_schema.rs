//! `SCHEMA.md` for a vault that has none yet (ported from `llm-wiki-rs`).

pub(super) const DEFAULT_SCHEMA_MD: &str = r#"# LLM Wiki Schema & Operating Conventions

You are the disciplined maintainer of this persistent **LLM Wiki** knowledge base (compatible with Obsidian Graph View and powered by QMD hybrid search).

## 1. Three-Layer Architecture
1. **`sources/` (Raw Sources)**: Curated collection of source documents. Immutable — read from them, never modify raw sources during synthesis.
2. **`wiki/` (The Wiki)**: LLM-owned directory of interlinked Markdown pages:
   - `wiki/sources/`: 1-to-1 summaries of files in `sources/`. **CRITICAL RULE**: The wiki filename MUST be identical to the source filename (e.g., `sources/docs/flow/lib.md` -> `wiki/sources/docs/flow/lib.md`). Never use auto-generated IDs or hashes as filenames.
   - `wiki/entities/`: Pages for concrete entities (projects, libraries, people, organizations).
   - `wiki/concepts/`: Pages for domain concepts, algorithms, architectures, and patterns.
   - `wiki/syntheses/`: Deep-dive comparisons, theses, and filed query analyses.
   - `wiki/index.md`: Content-oriented master catalog of every page in the wiki.
   - `wiki/log.md`: Chronological append-only record of ingests, queries, and lint passes.
3. **`SCHEMA.md` (The Schema)**: This configuration document defining conventions and workflows.

## 2. Obsidian Graph View Conventions
- Connect pages richly using Obsidian WikiLinks: `[[file-stem]]` or `[[relative/path|Display Alias]]`.
- Every wiki page MUST include YAML frontmatter with `title`, `category`, `tags`, and `updated_at`.
- Source summary pages MUST include `source_file: "[[sources/<path>|<filename>]]"` so Obsidian Graph View links the wiki summary directly to the raw source.

## 3. Core Operations
- **Ingest**: Read raw source -> Call `wiki_ingest_source` -> Create/update `entities/` and `concepts/` pages with cross-links -> Update `wiki/index.md` and `wiki/log.md`.
- **Query**: Search via `wiki_query` and read `wiki/index.md` -> Synthesize answer with `[[WikiLinks]]` citations -> File valuable syntheses back into `wiki/syntheses/`.
- **Lint**: Periodically run `wiki_lint` -> Resolve broken `[[WikiLinks]]`, connect orphan pages, and ingest un-ingested sources.
"#;
