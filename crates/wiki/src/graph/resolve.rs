//! Obsidian-style link resolution against the documents of a vault.

use crate::corpus::Doc;
use std::borrow::Cow;

struct Candidate<'a> {
    path: Cow<'a, str>,
    is_wiki: bool,
    rel_lower: String,
    scoped_lower: String,
    name_lower: String,
    stem_lower: String,
    aliases_lower: Vec<String>,
    parent_dir: String,
}

pub(crate) struct Resolver<'a> {
    candidates: Vec<Candidate<'a>>,
}

impl<'a> Resolver<'a> {
    pub(crate) fn new(docs: &'a [Doc]) -> Self {
        let candidates = docs
            .iter()
            .map(|doc| Candidate::new(doc, Cow::Borrowed(doc.path.as_str())))
            .collect();
        Self { candidates }
    }

    pub(crate) fn owned(docs: &[Doc]) -> Resolver<'static> {
        let candidates = docs
            .iter()
            .map(|doc| Candidate::new(doc, Cow::Owned(doc.path.clone())))
            .collect();
        Resolver { candidates }
    }

    /// Resolve a link target (before `#` and `|`) written in `from` to a document.
    pub(crate) fn resolve(&self, raw_spec: &str, from: Option<&str>) -> Option<&str> {
        let spec = raw_spec.trim().replace('\\', "/");
        let spec = spec.trim_start_matches("./").trim_start_matches('/');
        if spec.is_empty() {
            return None;
        }
        let spec_lower = spec.to_ascii_lowercase();
        let spec_md = if spec_lower.ends_with(".md") {
            spec_lower.clone()
        } else {
            format!("{spec_lower}.md")
        };
        if spec.contains('/') {
            if let Some(found) = self.by_path(&spec_lower, &spec_md) {
                return Some(found.path.as_ref());
            }
            if let Some(found) = self.by_category(&spec_lower) {
                return Some(found.path.as_ref());
            }
        }
        self.by_name(&spec_lower, from)
            .map(|candidate| candidate.path.as_ref())
    }

    fn by_path(&self, spec: &str, spec_md: &str) -> Option<&Candidate<'a>> {
        let suffix = format!("/{spec_md}");
        self.candidates
            .iter()
            .filter(|c| {
                [spec, spec_md].contains(&c.rel_lower.as_str())
                    || [spec, spec_md].contains(&c.scoped_lower.as_str())
                    || c.rel_lower.ends_with(&suffix)
                    || c.scoped_lower.ends_with(&suffix)
            })
            .min_by_key(|c| (c.rel_lower != spec_md, !c.is_wiki, c.path.len()))
    }

    /// `[[entities/slug]]` finds `wiki/entities/<domain>/slug.md`.
    fn by_category(&self, spec: &str) -> Option<&Candidate<'a>> {
        let without_wiki = spec.strip_prefix("wiki/").unwrap_or(spec);
        let prefix = ["entities/", "concepts/", "syntheses/"]
            .into_iter()
            .find(|prefix| without_wiki.starts_with(prefix))?;
        let leaf = without_wiki.rsplit('/').next()?;
        let leaf_stem = leaf.strip_suffix(".md").unwrap_or(leaf);
        if leaf_stem.is_empty() {
            return None;
        }
        self.candidates
            .iter()
            .filter(|c| {
                c.is_wiki
                    && c.scoped_lower.starts_with(prefix)
                    && (c.stem_lower == leaf_stem
                        || c.name_lower == leaf
                        || c.aliases_lower.iter().any(|a| a == leaf_stem || a == leaf))
            })
            .min_by(|a, b| {
                (a.stem_lower != leaf_stem, a.path.len(), a.path.as_ref()).cmp(&(
                    b.stem_lower != leaf_stem,
                    b.path.len(),
                    b.path.as_ref(),
                ))
            })
    }

    fn by_name(&self, spec: &str, from: Option<&str>) -> Option<&Candidate<'a>> {
        let stem_query = spec.strip_suffix(".md").unwrap_or(spec);
        let source_parent = from
            .and_then(|path| path.rsplit_once('/'))
            .map_or("", |(parent, _)| parent);
        self.candidates
            .iter()
            .filter(|c| {
                c.stem_lower == stem_query
                    || c.name_lower == spec
                    || c.aliases_lower.iter().any(|a| a == stem_query || a == spec)
            })
            .min_by(|a, b| {
                (
                    source_parent.is_empty() || a.parent_dir != source_parent,
                    a.stem_lower != stem_query,
                    !a.is_wiki,
                    a.path.len(),
                    a.path.as_ref(),
                )
                    .cmp(&(
                        source_parent.is_empty() || b.parent_dir != source_parent,
                        b.stem_lower != stem_query,
                        !b.is_wiki,
                        b.path.len(),
                        b.path.as_ref(),
                    ))
            })
    }
}

impl<'a> Candidate<'a> {
    fn new(doc: &Doc, path: Cow<'a, str>) -> Self {
        Self {
            path,
            is_wiki: doc.is_wiki,
            rel_lower: doc.path.to_ascii_lowercase(),
            scoped_lower: doc.scoped.to_ascii_lowercase(),
            name_lower: doc.file_name().to_ascii_lowercase(),
            stem_lower: doc.stem().to_ascii_lowercase(),
            aliases_lower: doc
                .aliases
                .iter()
                .map(|alias| alias.to_ascii_lowercase())
                .collect(),
            parent_dir: doc
                .path
                .rsplit_once('/')
                .map_or(String::new(), |(parent, _)| parent.to_string()),
        }
    }
}
