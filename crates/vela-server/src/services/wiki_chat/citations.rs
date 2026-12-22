//! The answer graph and the citations an answer may claim. Both touch the vault, so they run on
//! the blocking pool and honour the turn's cancellation and deadline.
use super::answer_graph::{AnswerGraphLimits, Evidence, EvidenceTier, answer_graph};
use ::wiki::Wiki;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

pub(super) async fn make_graph_snapshot(
    engine: Wiki,
    evidence: Evidence,
    max_nodes: usize,
    revision: u64,
    cancellation: CancellationToken,
    deadline: tokio::time::Instant,
) -> Result<Value, &'static str> {
    let mut handle = tokio::task::spawn_blocking(move || {
        let data = engine
            .graph()
            .data(None)
            .map_err(|_| "knowledge_unavailable")?;
        let mut graph = answer_graph(data, &evidence, AnswerGraphLimits { max_nodes });
        graph["revision"] = json!(revision);
        Ok::<_, &'static str>(graph)
    });
    tokio::select! {
        biased;
        _ = cancellation.cancelled() => {
            handle.abort();
            Err("cancelled")
        }
        _ = tokio::time::sleep_until(deadline) => {
            handle.abort();
            Err("timeout")
        }
        result = &mut handle => result.map_err(|_| "knowledge_unavailable")?,
    }
}

pub(super) async fn promote_answer_citations(
    engine: Wiki,
    answer: &str,
    evidence: &mut Evidence,
    cancellation: CancellationToken,
    deadline: tokio::time::Instant,
) -> Result<(Vec<String>, bool), &'static str> {
    let targets = wikilink_targets(answer);
    let mut handle = tokio::task::spawn_blocking(move || {
        targets
            .into_iter()
            .filter_map(|target| {
                engine
                    .graph()
                    .resolve_wikilink(&target, None)
                    .ok()
                    .flatten()
            })
            .collect::<Vec<_>>()
    });
    let resolved = tokio::select! {
        biased;
        _ = cancellation.cancelled() => {
            handle.abort();
            return Err("cancelled");
        }
        _ = tokio::time::sleep_until(deadline) => {
            handle.abort();
            return Err("timeout");
        }
        result = &mut handle => result.map_err(|_| "knowledge_unavailable")?,
    };
    let mut citations = Vec::new();
    let mut changed = false;
    for path in resolved {
        if evidence.contains(&path) {
            changed |= evidence.record(&path, EvidenceTier::Cited, None);
            if !citations.contains(&path) {
                citations.push(path);
            }
        }
    }
    Ok((citations, changed))
}

fn wikilink_targets(answer: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let mut cursor = 0;
    while let Some(start) = answer[cursor..].find("[[") {
        let content_start = cursor + start + 2;
        let Some(end) = answer[content_start..].find("]]") else {
            break;
        };
        let content_end = content_start + end;
        let target = answer[content_start..content_end]
            .split('|')
            .next()
            .unwrap_or_default()
            .split('#')
            .next()
            .unwrap_or_default()
            .trim()
            .trim_start_matches("qmd://")
            .to_owned();
        if !target.is_empty() && !targets.contains(&target) {
            targets.push(target);
        }
        cursor = content_end + 2;
    }
    targets
}
