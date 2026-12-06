//! Vault Markdown, index, graph, maintain, sync và catalog tool wiki.

mod config;
mod error;
#[allow(dead_code)] // Parser and chunker are consumed by the index tickets.
mod markdown;
mod vault;
mod wiki;

pub use config::WikiConfig;
pub use error::WikiError;
pub use markdown::{
    ParsedFrontmatter, TypedMetaValue, fold_vietnamese, parse_frontmatter, slugify,
};
pub use vault::{
    Applied, DocPath, Files, Origin, Page, Revision, Scope, TreeNode, VaultEvent, WriteTopicSource,
    WrittenTopicSource,
};
pub use wiki::{Wiki, WikiBuilder};
