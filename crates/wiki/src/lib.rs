//! Vault Markdown, index, graph, maintain, sync và catalog tool wiki.

mod config;
mod corpus;
mod embed;
mod error;
mod graph;
mod index;
mod maintain;
#[allow(dead_code)] // Parser and chunker are consumed by the index tickets.
mod markdown;
mod search;
mod sync;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
mod tools;
mod vault;
mod wiki;

pub use config::WikiConfig;
pub use embed::{EmbedError, EmbeddingProvider, LocalNgramEmbedder};
pub use error::WikiError;
pub use graph::{Graph, GraphData, GraphEdge, GraphNode};
pub use maintain::{
    BrokenLinkItem, FlaggedClaimItem, IncompleteIngestItem, IngestState, LintReport, LogAction,
    LogEntry, Maintain, NewLogEntry, PendingSource, SourceEntry, SourceIngestState, SourceMatch,
    StaleWikiPageItem, Template, TemplateId, UningestedSourceItem, UnlinkedMentionItem, WikiStatus,
};
pub use markdown::{
    ParsedFrontmatter, TypedMetaValue, fold_vietnamese, parse_frontmatter, slugify,
};
pub use search::{Hit, Search, SearchMode, SearchQuery};
pub use sync::{
    DeferReason, DisabledReason, GitAuthor, MergeOutcome, PushOutcome, RemoteError, SyncConfig,
    SyncError, SyncErrorKind, SyncReport, SyncStatus, VaultRemote, WikiSync, classify_stderr,
    is_unsafe_remote, safe_remote, sanitize,
};
pub use tools::{
    Access, CallCtx, Policy, ReadBudget, ToolError, ToolResult, ToolSpec, WikiTools, is_read_only,
};
pub use vault::{
    Applied, DocPath, Files, Origin, Page, Revision, Scope, TreeNode, VaultEvent, WriteTopicSource,
    WrittenTopicSource,
};
pub use wiki::{Wiki, WikiBuilder};
