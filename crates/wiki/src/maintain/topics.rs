//! `<domain>/<topic>` folders that have source summaries but no synthesis yet
//! (ported from `llm-wiki-rs` `find_unsynthesized_topics`).

use crate::WikiError;
use crate::corpus::Doc;
use crate::graph::build_edges;
use crate::index::Index;
use std::collections::{BTreeMap, HashSet};

/// `<domain>/<topic>` of a document, from frontmatter `domain`/`topic`, a `topic/...` tag or its path.
fn topic_of(doc: &Doc, category: &str) -> Option<String> {
    if let Some(map) = doc.json_map.as_ref() {
        let field = |key: &str| {
            map.get(key)
                .and_then(|value| value.as_str())
                .map(str::trim)
                .filter(|text| !text.is_empty())
        };
        match (field("domain"), field("topic")) {
            (Some(domain), Some(topic)) if domain != topic => {
                return Some(format!("{domain}/{topic}"));
            }
            (Some(one), _) | (None, Some(one)) => return Some(one.to_string()),
            (None, None) => {}
        }
        for tag in &doc.frontmatter_tags {
            let clean = tag.trim().trim_start_matches('#');
            if let Some(rest) = clean.strip_prefix("topic/")
                && !rest.trim().is_empty()
            {
                return Some(rest.trim().to_string());
            }
        }
    }
    let scoped = doc.scoped.trim_start_matches('/');
    if category == "source_summary" || scoped.starts_with("sources/") {
        let under = scoped.strip_prefix("sources/").unwrap_or(scoped);
        under
            .rsplit_once('/')
            .map(|(parent, _)| parent.trim())
            .filter(|parent| !parent.is_empty())
            .map(str::to_string)
    } else {
        ["entities/", "concepts/", "syntheses/"]
            .iter()
            .find_map(|prefix| scoped.strip_prefix(prefix))
            .and_then(|rest| rest.rsplit_once('/'))
            .map(|(parent, _)| parent.trim())
            .filter(|parent| !parent.is_empty())
            .map(str::to_string)
    }
}

pub(super) fn unsynthesized_topics(docs: &[Doc], index: &Index) -> Result<Vec<String>, WikiError> {
    let mut topic_sources: BTreeMap<String, Vec<&Doc>> = BTreeMap::new();
    for doc in docs.iter().filter(|doc| {
        doc.is_wiki && (doc.category() == "source_summary" || doc.scoped.starts_with("sources/"))
    }) {
        if let Some(topic) = topic_of(doc, "source_summary") {
            topic_sources.entry(topic).or_default().push(doc);
        }
    }
    let syntheses: Vec<&Doc> = docs
        .iter()
        .filter(|doc| {
            doc.is_wiki && (doc.category() == "synthesis" || doc.scoped.starts_with("syntheses/"))
        })
        .collect();
    if syntheses.is_empty() {
        return Ok(topic_sources.into_keys().collect());
    }

    let linked: HashSet<(String, String)> = build_edges(docs)
        .into_iter()
        .filter_map(|edge| Some((edge.source_rel_path, edge.resolved_rel_path?)))
        .collect();
    let synthesis_paths: Vec<String> = syntheses.iter().map(|doc| doc.path.clone()).collect();
    let mut unsynthesized = Vec::new();
    for (topic, sources) in topic_sources {
        let lower = topic.to_ascii_lowercase();
        let leaf = lower
            .rsplit_once('/')
            .map_or(lower.as_str(), |(_, leaf)| leaf);
        let metadata_covered = syntheses.iter().any(|synth| {
            let text = format!(
                "{} {} {}",
                synth.scoped,
                synth.title,
                synth.raw_yaml.as_deref().unwrap_or("")
            )
            .to_ascii_lowercase();
            topic_of(synth, "synthesis").map(|value| value.to_ascii_lowercase())
                == Some(lower.clone())
                || text.contains(&lower)
                || (leaf.len() >= 3 && text.contains(leaf))
                || sources.iter().any(|source| {
                    text.contains(&source.scoped.to_ascii_lowercase())
                        || (source.stem().len() >= 4
                            && text.contains(&source.stem().to_ascii_lowercase()))
                })
        });
        let linked_covered = syntheses.iter().any(|synth| {
            sources.iter().any(|source| {
                linked.contains(&(synth.path.clone(), source.path.clone()))
                    || linked.contains(&(source.path.clone(), synth.path.clone()))
            })
        });

        let mut body_terms = vec![lower.clone()];
        if leaf.len() >= 3 && !body_terms.iter().any(|term| term == leaf) {
            body_terms.push(leaf.to_string());
        }
        for source in &sources {
            let scoped = source.scoped.to_ascii_lowercase();
            if !body_terms.contains(&scoped) {
                body_terms.push(scoped);
            }
            if source.stem().len() >= 4 {
                let stem = source.stem().to_ascii_lowercase();
                if !body_terms.contains(&stem) {
                    body_terms.push(stem);
                }
            }
        }
        let body_covered = !metadata_covered
            && !linked_covered
            && index.body_contains_any(&synthesis_paths, &body_terms)?;
        if !metadata_covered && !linked_covered && !body_covered {
            unsynthesized.push(topic);
        }
    }
    Ok(unsynthesized)
}
