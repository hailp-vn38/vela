//! Markdown parsing: frontmatter, wikilinks, chunks and text helpers.

mod chunker;
mod frontmatter;
mod parser;
mod text;
mod wikilink;

#[cfg(test)]
mod tests;

pub use frontmatter::{ParsedFrontmatter, TypedMetaValue, parse_frontmatter};
pub use text::{fold_vietnamese, slugify};

pub(crate) use chunker::{ChunkConfig, smart_chunk_markdown};
pub(crate) use frontmatter::{FrontmatterFields, derive_frontmatter_fields};
pub(crate) use parser::{
    ExtractedLink, ExtractedLinkType, ParsedMarkdownDoc, parse_markdown_document,
};
pub(crate) use text::sanitize_topic_folder;
pub(crate) use wikilink::strip_wikilink_targets;
