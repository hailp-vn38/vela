//! BM25 full-text search over `documents_fts`.

use super::{Hit, SearchQuery, filter_sql};
use crate::WikiError;
use crate::index::{Index, fold_text};
use rusqlite::params_from_iter;
use std::collections::BTreeSet;

/// Words of at least this many chars also match as prefixes.
const MIN_PREFIX_CHARS: usize = 4;
/// Share of the query's words a document must contain to count as a match.
const MIN_TERM_COVERAGE: f32 = 0.6;

fn words(text: &str) -> Vec<String> {
    fold_text(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

fn allows_prefix(word: &str) -> bool {
    word.chars().count() >= MIN_PREFIX_CHARS
}

fn fts_expression(words: &[String], joiner: &str) -> String {
    words
        .iter()
        .map(|word| {
            let star = if allows_prefix(word) { "*" } else { "" };
            format!("\"{word}\"{star}")
        })
        .collect::<Vec<_>>()
        .join(joiner)
}

/// Whether `document` (folded FTS text) holds enough of the query `words`.
fn meets_term_coverage(words: &[String], document: &str) -> bool {
    let terms: BTreeSet<&str> = document
        .split(|c: char| !c.is_alphanumeric())
        .filter(|term| !term.is_empty())
        .collect();
    let covered = words
        .iter()
        .filter(|word| {
            if allows_prefix(word) {
                terms
                    .range(word.as_str()..)
                    .next()
                    .is_some_and(|term| term.starts_with(word.as_str()))
            } else {
                terms.contains(word.as_str())
            }
        })
        .count();
    covered as f32 / words.len() as f32 >= MIN_TERM_COVERAGE
}

/// The line holding the most query words, accents matched exactly counting extra
/// and reference lines (`- **Source…`) losing ties to prose; else the first non-empty line.
fn snippet(body: &str, text: &str, words: &[String]) -> String {
    let exact: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().count() >= 2)
        .map(str::to_lowercase)
        .collect();
    let score = |line: &str| {
        let folded = fold_text(line);
        let folded_hits = words.iter().filter(|w| folded.contains(w.as_str())).count();
        if folded_hits == 0 {
            return 0;
        }
        let lower = line.to_lowercase();
        let exact_hits = exact.iter().filter(|w| lower.contains(w.as_str())).count();
        let trimmed = line.trim();
        let reference = trimmed.starts_with("> **Raw Sources:**")
            || trimmed.starts_with("- **Source")
            || trimmed.starts_with("- Raw source:");
        folded_hits * 4 + exact_hits * 2 + usize::from(!reference)
    };
    let mut best = ("", 0);
    for line in body.lines() {
        let line_score = score(line);
        if line_score > best.1 {
            best = (line, line_score);
        }
    }
    let line = if best.1 > 0 {
        best.0
    } else {
        body.lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("")
    };
    line.trim().chars().take(240).collect()
}

/// Pages matching every query word; when none do, pages matching any of them.
/// Either way a page must hold [`MIN_TERM_COVERAGE`] of the words.
pub(super) fn search(
    index: &Index,
    query: &SearchQuery,
    limit: usize,
) -> Result<Vec<Hit>, WikiError> {
    let words = words(&query.text);
    if words.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }
    let hits = matching(index, query, &words, " AND ", limit)?;
    if !hits.is_empty() {
        return Ok(hits);
    }
    matching(index, query, &words, " OR ", limit)
}

fn matching(
    index: &Index,
    query: &SearchQuery,
    words: &[String],
    joiner: &str,
    limit: usize,
) -> Result<Vec<Hit>, WikiError> {
    let (filter, filter_params) = filter_sql(query);
    let overfetch = limit.saturating_mul(5).max(50);
    let sql = format!(
        "SELECT d.rel_path, d.title, d.raw_body, bm25(documents_fts, 5.0, 3.0, 1.0, 2.0),
                documents_fts.title || ' ' || documents_fts.headings || ' ' ||
                documents_fts.body || ' ' || documents_fts.tags
         FROM documents_fts JOIN documents d ON d.id = documents_fts.rowid
         WHERE documents_fts MATCH ?{filter}
         ORDER BY 4 ASC LIMIT {overfetch}"
    );
    let mut all = vec![fts_expression(words, joiner)];
    all.extend(filter_params);
    let conn = index.conn()?;
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(all), |row| {
        let raw: f64 = row.get(3)?;
        let strength = raw.abs();
        let hit = Hit {
            path: row.get(0)?,
            title: row.get(1)?,
            score: (strength / (1.0 + strength)) as f32,
            snippet: snippet(&row.get::<_, String>(2)?, &query.text, words),
        };
        Ok((hit, row.get::<_, String>(4)?))
    })?;
    let mut hits = Vec::new();
    for row in rows {
        let (hit, document) = row?;
        if meets_term_coverage(words, &document) {
            hits.push(hit);
            if hits.len() == limit {
                break;
            }
        }
    }
    Ok(hits)
}
