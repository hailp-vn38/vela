//! Vault Markdown, index, graph, maintain, sync và catalog tool wiki.

mod config;
mod error;
#[allow(dead_code)] // Parser and chunker are consumed by the index tickets.
mod markdown;
mod sync;
mod vault;
mod wiki;

#[cfg(feature = "test-support")]
pub mod test_support {
    pub use crate::sync::ScriptedRemote;
}

pub use config::WikiConfig;
pub use error::WikiError;
pub use markdown::{
    ParsedFrontmatter, TypedMetaValue, fold_vietnamese, parse_frontmatter, slugify,
};
pub use sync::{
    DeferReason, DisabledReason, GitAuthor, MergeOutcome, PushOutcome, RemoteError, SyncConfig,
    SyncError, SyncErrorKind, SyncReport, SyncStatus, VaultRemote, WikiSync, classify_stderr,
    is_unsafe_remote, safe_remote, sanitize,
};
pub use vault::{
    Applied, DocPath, Files, Origin, Page, Revision, Scope, TreeNode, VaultEvent, WriteTopicSource,
    WrittenTopicSource,
};
pub use wiki::{Wiki, WikiBuilder};
