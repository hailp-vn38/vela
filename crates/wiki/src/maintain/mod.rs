//! `wiki.maintain()`: keeping a vault in order. `refresh`, `lint`, ingest
//! state as data (no prompts), `index.md`, `log.md` and the `SCHEMA.md` templates.

// Only `apply_ingest_file_blocks` (no caller yet, kept per ticket 04) uses this.
#[cfg_attr(not(test), allow(dead_code))]
mod blocks;
mod clock;
mod default_schema;
pub(crate) mod index_md;
mod ingest;
mod ingest_state;
mod lint;
mod lint_report;
mod log;
mod render;
mod template;
mod topics;

#[cfg(test)]
mod tests;

pub use ingest_state::{
    IngestState, PendingSource, SourceEntry, SourceIngestState, SourceMatch, WikiStatus,
};
pub use lint_report::{
    BrokenLinkItem, FlaggedClaimItem, IncompleteIngestItem, LintReport, StaleWikiPageItem,
    UningestedSourceItem, UnlinkedMentionItem,
};
pub use log::{LogAction, LogEntry, NewLogEntry};
pub use template::{Template, TemplateId};

#[allow(unused_imports)] // Used by the catalog ticket; tests use them now.
pub(crate) use ingest::{FileSynthesisRequest, IngestSourceRequest, IngestSourceResponse};

use crate::WikiError;
use crate::corpus::Corpus;
use crate::index::Index;
use crate::vault::Files;
use std::path::Path;

const SCHEMA_FILE: &str = "SCHEMA.md";

#[derive(Clone, Copy)]
pub struct Maintain<'a> {
    files: Files<'a>,
    index: &'a Index,
    root: &'a Path,
    writable: bool,
}

impl<'a> Maintain<'a> {
    pub(crate) fn new(files: Files<'a>, index: &'a Index, root: &'a Path, writable: bool) -> Self {
        Self {
            files,
            index,
            root,
            writable,
        }
    }

    /// Sync the index with the files, embed chunks that have no vector yet and
    /// rebuild `wiki/index.md`.
    pub fn refresh(&self) -> Result<(), WikiError> {
        self.index.sync()?;
        self.index.embed_pending()?;
        if self.writable {
            index_md::sync(&self.files)?;
        }
        Ok(())
    }

    /// Reindex exactly `paths` and rebuild `wiki/index.md` when they affect it.
    /// Never calls the embedder.
    pub(crate) fn refresh_paths(&self, paths: &[String]) -> Result<(), WikiError> {
        self.index.reindex_paths(paths)?;
        if self.writable && index_md::affects_index(paths) {
            index_md::sync(&self.files)?;
        }
        Ok(())
    }

    /// Embed chunks that have no vector yet; returns how many were embedded.
    pub(crate) fn embed_pending(&self) -> Result<usize, WikiError> {
        self.index.embed_pending()
    }

    /// Number of raw sources and wiki pages.
    pub fn status(&self) -> Result<WikiStatus, WikiError> {
        let corpus = Corpus::load(&self.files)?;
        Ok(ingest_state::status_of(&corpus.docs))
    }

    /// `SCHEMA.md` at the vault root; the default schema when the file is missing.
    pub fn schema(&self) -> Result<String, WikiError> {
        match std::fs::read_to_string(self.root.join(SCHEMA_FILE)) {
            Ok(text) => Ok(text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Ok(default_schema::DEFAULT_SCHEMA_MD.to_string())
            }
            Err(error) => Err(WikiError::io(error)),
        }
    }

    pub fn set_schema(&self, body: &str) -> Result<(), WikiError> {
        if !self.writable {
            return Err(WikiError::ReadOnly);
        }
        std::fs::write(self.root.join(SCHEMA_FILE), body).map_err(WikiError::io)
    }

    /// Write the `SCHEMA.md` of a built-in template and return the template.
    pub fn apply_template(&self, id: TemplateId) -> Result<Template, WikiError> {
        let template = template::get_template(id);
        self.set_schema(&template.schema_md)?;
        Ok(template)
    }
}
