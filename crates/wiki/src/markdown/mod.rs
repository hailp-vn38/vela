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

#[allow(unused_imports)] // Consumed by the index tickets.
pub(crate) use chunker::{ChunkConfig, MarkdownChunk, smart_chunk_markdown};
#[allow(unused_imports)]
pub(crate) use parser::{
    ExtractedLink, ExtractedLinkType, ParsedMarkdownDoc, parse_markdown_document,
};
pub(crate) use text::sanitize_topic_folder;
#[allow(unused_imports)]
pub(crate) use wikilink::{extract_wikilinks_from_line, strip_wikilink_targets};
