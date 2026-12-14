//! Graph types and their construction from parsed documents.

use super::Resolver;
use crate::corpus::Doc;
use crate::{Scope, WikiError};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphNode {
    /// Vault-relative path.
    pub rel_path: String,
    /// File stem.
    pub label: String,
    pub title: String,
    pub collection: Scope,
    pub category: String,
    pub tags: Vec<String>,
    /// Links from non-system pages to this page.
    pub inbound_degree: usize,
    pub outbound_degree: usize,
    /// No inbound link from a non-system page (system pages are never orphans).
    pub is_orphan: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphEdge {
    pub source_rel_path: String,
    /// Link text as written, e.g. `concepts/bm25#Scoring|BM25`.
    pub raw_target: String,
    /// Part of the target before `#` and `|`.
    pub target_path_spec: String,
    pub target_heading: Option<String>,
    pub display_alias: Option<String>,
    /// `wikilink`, `embed` or `markdown`.
    pub link_type: String,
    /// `None` when no page matches (dangling link).
    pub resolved_rel_path: Option<String>,
    pub line_number: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphData {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    /// Targets that appear in links but have no file yet.
    pub unresolved_targets: Vec<String>,
}

pub(crate) fn build_edges(docs: &[Doc]) -> Vec<GraphEdge> {
    let resolver = Resolver::new(docs);
    build_edges_with_resolver(docs, &resolver)
}

pub(super) fn build_edges_with_resolver(docs: &[Doc], resolver: &Resolver<'_>) -> Vec<GraphEdge> {
    let mut edges = Vec::new();
    for doc in docs {
        for link in &doc.links {
            edges.push(GraphEdge {
                source_rel_path: doc.path.clone(),
                raw_target: link.raw_target.clone(),
                target_path_spec: link.target_path_spec.clone(),
                target_heading: link.target_heading.clone(),
                display_alias: link.display_alias.clone(),
                link_type: link.link_type.as_str().to_string(),
                resolved_rel_path: resolver
                    .resolve(&link.target_path_spec, Some(&doc.path))
                    .map(str::to_owned),
                line_number: link.line_number,
            });
        }
    }
    edges
}

pub(crate) fn canonical_graph_path(data: &GraphData, input: &str) -> String {
    let input = input.trim().replace('\\', "/");
    let with_md = if input.ends_with(".md") {
        input.clone()
    } else {
        format!("{input}.md")
    };
    data.nodes
        .iter()
        .filter(|node| {
            let scope_prefix = match node.collection {
                Scope::Wiki => "wiki/",
                Scope::Raw => "sources/",
                Scope::All => "",
            };
            let scoped = node
                .rel_path
                .strip_prefix(scope_prefix)
                .unwrap_or(&node.rel_path);
            node.rel_path == input
                || node.rel_path == with_md
                || scoped == input
                || scoped == with_md
                || node.label.eq_ignore_ascii_case(&input)
        })
        .min_by_key(|node| {
            (
                node.rel_path != input && node.rel_path != with_md,
                node.collection != Scope::Wiki,
                node.rel_path.len(),
            )
        })
        .map_or(input, |node| node.rel_path.clone())
}

pub(crate) fn focused_graph_data(data: &GraphData, focus: &str) -> GraphData {
    let center = canonical_graph_path(data, focus);
    let mut keep = HashSet::from([center.clone()]);
    for edge in &data.edges {
        let Some(target) = edge.resolved_rel_path.as_ref() else {
            continue;
        };
        if edge.source_rel_path == center {
            keep.insert(target.clone());
        } else if *target == center {
            keep.insert(edge.source_rel_path.clone());
        }
    }
    let wanted = |path: &str| keep.contains(path);
    let nodes = data
        .nodes
        .iter()
        .filter(|node| wanted(&node.rel_path))
        .cloned()
        .collect();
    let edges: Vec<GraphEdge> = data
        .edges
        .iter()
        .filter(|edge| {
            wanted(&edge.source_rel_path)
                && match &edge.resolved_rel_path {
                    Some(target) => wanted(target),
                    None => edge.source_rel_path == center,
                }
        })
        .cloned()
        .collect();
    let mut unresolved_targets: Vec<String> = edges
        .iter()
        .filter(|edge| edge.resolved_rel_path.is_none())
        .map(|edge| edge.target_path_spec.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    unresolved_targets.sort();
    GraphData {
        nodes,
        edges,
        unresolved_targets,
    }
}

pub(super) fn graph_data_with_resolver(
    docs: &[Doc],
    resolver: &Resolver<'_>,
) -> Result<GraphData, WikiError> {
    let all_edges = build_edges_with_resolver(docs, resolver);
    let system: HashSet<&str> = docs
        .iter()
        .filter(|doc| doc.is_system())
        .map(|doc| doc.path.as_str())
        .collect();
    let mut inbound: HashMap<&str, usize> = HashMap::new();
    let mut outbound: HashMap<&str, usize> = HashMap::new();
    for edge in &all_edges {
        *outbound.entry(edge.source_rel_path.as_str()).or_default() += 1;
        if let Some(target) = edge.resolved_rel_path.as_deref()
            && target != edge.source_rel_path
            && !system.contains(edge.source_rel_path.as_str())
        {
            *inbound.entry(target).or_default() += 1;
        }
    }

    let nodes = docs
        .iter()
        .map(|doc| {
            let inbound_degree = inbound.get(doc.path.as_str()).copied().unwrap_or(0);
            GraphNode {
                rel_path: doc.path.clone(),
                label: doc.stem().to_string(),
                title: doc.title.clone(),
                collection: if doc.is_wiki { Scope::Wiki } else { Scope::Raw },
                category: doc.category(),
                tags: doc.tags.clone(),
                inbound_degree,
                outbound_degree: outbound.get(doc.path.as_str()).copied().unwrap_or(0),
                is_orphan: !doc.is_system() && inbound_degree == 0,
            }
        })
        .collect();

    let edges = all_edges;
    let mut unresolved_targets: Vec<String> = edges
        .iter()
        .filter(|edge| edge.resolved_rel_path.is_none())
        .map(|edge| edge.target_path_spec.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    unresolved_targets.sort();
    Ok(GraphData {
        nodes,
        edges,
        unresolved_targets,
    })
}
