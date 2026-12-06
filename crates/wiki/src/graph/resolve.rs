//! Obsidian-style link resolution against the documents of a vault.

use crate::corpus::Doc;

struct Candidate<'a> {
    doc: &'a Doc,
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
            .map(|doc| Candidate {
                doc,
                rel_lower: doc.path.to_ascii_lowercase(),
                scoped_lower: doc.scoped.to_ascii_lowercase(),
                name_lower: doc.file_name().to_ascii_lowercase(),
                stem_lower: doc.stem().to_ascii_lowercase(),
                aliases_lower: doc
                    .parsed
                    .frontmatter
                    .aliases
                    .iter()
                    .map(|alias| alias.to_ascii_lowercase())
                    .collect(),
                parent_dir: doc
                    .path
                    .rsplit_once('/')
                    .map_or(String::new(), |(parent, _)| parent.to_string()),
            })
            .collect();
        Self { candidates }
    }

    /// Resolve a link target (before `#` and `|`) written in `from` to a document.
    pub(crate) fn resolve(&self, raw_spec: &str, from: Option<&str>) -> Option<&'a Doc> {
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
                return Some(found);
            }
            if let Some(found) = self.by_category(&spec_lower) {
                return Some(found);
            }
        }
        self.by_name(&spec_lower, from)
    }

    fn by_path(&self, spec: &str, spec_md: &str) -> Option<&'a Doc> {
        let suffix = format!("/{spec_md}");
        self.candidates
            .iter()
            .filter(|c| {
                [spec, spec_md].contains(&c.rel_lower.as_str())
                    || [spec, spec_md].contains(&c.scoped_lower.as_str())
                    || c.rel_lower.ends_with(&suffix)
                    || c.scoped_lower.ends_with(&suffix)
            })
            .min_by_key(|c| (c.rel_lower != spec_md, !c.doc.is_wiki, c.doc.path.len()))
            .map(|c| c.doc)
    }

    /// `[[entities/slug]]` finds `wiki/entities/<domain>/slug.md`.
    fn by_category(&self, spec: &str) -> Option<&'a Doc> {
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
                c.doc.is_wiki
                    && c.scoped_lower.starts_with(prefix)
                    && (c.stem_lower == leaf_stem
                        || c.name_lower == leaf
                        || c.aliases_lower.iter().any(|a| a == leaf_stem || a == leaf))
            })
            .min_by(|a, b| {
                (a.stem_lower != leaf_stem, a.doc.path.len(), &a.doc.path).cmp(&(
                    b.stem_lower != leaf_stem,
                    b.doc.path.len(),
                    &b.doc.path,
                ))
            })
            .map(|c| c.doc)
    }

    fn by_name(&self, spec: &str, from: Option<&str>) -> Option<&'a Doc> {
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
                let key = |c: &Candidate<'_>| {
                    (
                        source_parent.is_empty() || c.parent_dir != source_parent,
                        c.stem_lower != stem_query,
                        !c.doc.is_wiki,
                        c.doc.path.len(),
                        c.doc.path.clone(),
                    )
                };
                key(a).cmp(&key(b))
            })
            .map(|c| c.doc)
    }
}
