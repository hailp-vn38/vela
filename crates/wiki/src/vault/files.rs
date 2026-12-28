//! `wiki.files()`: the public file API over a vault.

use super::topic_source::{self, WriteTopicSource, WrittenTopicSource};
use super::{Applied, DocPath, Origin, Page, Revision, Scope, TreeNode, Vault};
use crate::WikiError;
use crate::index::Index;
use crate::maintain::index_md;

/// File operations on a vault. Paths are vault-relative (`wiki/a.md`,
/// `sources/x/y.md`). Writes from a reader fail with `WikiError::ReadOnly`.
#[derive(Clone, Copy)]
pub struct Files<'a> {
    vault: &'a Vault,
    index: &'a Index,
    origin: Origin,
}

impl<'a> Files<'a> {
    pub(crate) fn new(vault: &'a Vault, index: &'a Index, origin: Origin) -> Self {
        Self {
            vault,
            index,
            origin,
        }
    }

    /// The same operations, with changes attributed to `origin`.
    pub fn origin(self, origin: Origin) -> Self {
        Self { origin, ..self }
    }

    pub(crate) fn index(&self) -> &Index {
        self.index
    }

    /// Write a generated page without emitting a change event.
    pub(crate) fn write_generated(&self, path: &str, content: &str) -> Result<(), WikiError> {
        self.vault.write_generated(&DocPath::parse(path)?, content)
    }

    /// Keep `wiki/index.md` in step after a change; a failure here must not fail the change.
    fn after_change(&self, applied: Applied) -> Applied {
        if index_md::affects_index(&applied.paths)
            && let Err(error) = index_md::sync(self)
        {
            tracing::warn!(%error, "failed to update wiki/index.md");
        }
        applied
    }

    pub fn read(&self, path: &str) -> Result<Page, WikiError> {
        self.vault.read_page(&DocPath::parse(path)?)
    }

    pub fn exists(&self, path: &str) -> Result<bool, WikiError> {
        self.vault.exists(&DocPath::parse(path)?)
    }

    /// Write `content`; with `expect`, fail with `Conflict` unless the file
    /// still has that revision.
    pub fn write(
        &self,
        path: &str,
        content: &str,
        expect: Option<&Revision>,
    ) -> Result<Applied, WikiError> {
        let applied = self
            .vault
            .write(self.origin, &DocPath::parse(path)?, content, expect)?;
        Ok(self.after_change(applied))
    }

    /// Write a new document; fails with `AlreadyExists` instead of replacing one.
    pub fn create(&self, path: &str, content: &str) -> Result<Applied, WikiError> {
        let applied = self
            .vault
            .create(self.origin, &DocPath::parse(path)?, content)?;
        Ok(self.after_change(applied))
    }

    pub fn move_file(&self, from: &str, to: &str) -> Result<Applied, WikiError> {
        let applied =
            self.vault
                .move_file(self.origin, &DocPath::parse(from)?, &DocPath::parse(to)?)?;
        Ok(self.after_change(applied))
    }

    pub fn delete(&self, path: &str) -> Result<Applied, WikiError> {
        let applied = self.vault.delete(self.origin, &DocPath::parse(path)?)?;
        Ok(self.after_change(applied))
    }

    pub fn tree(&self, scope: Scope) -> Result<TreeNode, WikiError> {
        self.vault.tree(scope)
    }

    /// Save a raw source as `sources/<domain>/<topic>/<stem>.md` with frontmatter.
    pub fn write_topic_source(
        &self,
        request: WriteTopicSource,
    ) -> Result<WrittenTopicSource, WikiError> {
        let rendered = topic_source::render(&request);
        let applied = self.write(&rendered.path, &rendered.markdown, None)?;
        Ok(rendered.into_written(applied.revision, &request))
    }

    /// Like [`Self::write_topic_source`], but a different source already saved under that name is
    /// kept: the new one gets a `-2`, `-3`… suffix. Saving the same source again changes nothing.
    pub fn write_new_topic_source(
        &self,
        mut request: WriteTopicSource,
    ) -> Result<WrittenTopicSource, WikiError> {
        let mut suffix = 1;
        let first = topic_source::render(&request).path;
        let stem = first.rsplit('/').next().unwrap_or(&first);
        let stem = stem.trim_end_matches(".md").to_owned();
        loop {
            let rendered = topic_source::render(&request);
            match self.create(&rendered.path, &rendered.markdown) {
                Ok(applied) => return Ok(rendered.into_written(applied.revision, &request)),
                Err(WikiError::AlreadyExists(_)) => {
                    let existing = self.read(&rendered.path)?;
                    if existing.content == rendered.markdown {
                        return Ok(rendered.into_written(Some(existing.revision), &request));
                    }
                    suffix += 1;
                    request.file_stem = Some(format!("{stem}-{suffix}"));
                }
                Err(error) => return Err(error),
            }
        }
    }
}
