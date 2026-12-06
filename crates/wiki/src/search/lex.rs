//! BM25 full-text search over `documents_fts`.

use super::{Hit, SearchQuery, filter_sql};
use crate::WikiError;
use crate::index::{Index, fold_text};
use rusqlite::params_from_iter;

/// Words of at least this many chars also match as prefixes.
const MIN_PREFIX_CHARS: usize = 4;

fn words(text: &str) -> Vec<String> {
    fold_text(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

fn fts_expression(words: &[String]) -> String {
    words
        .iter()
        .map(|word| {
            let star = if word.chars().count() >= MIN_PREFIX_CHARS {
                "*"
            } else {
                ""
            };
            format!("\"{word}\"{star}")
        })
        .collect::<Vec<_>>()
        .join(" OR ")
}

fn snippet(body: &str, words: &[String]) -> String {
    let line = body
        .lines()
        .find(|line| {
            let folded = fold_text(line);
            words.iter().any(|word| folded.contains(word.as_str()))
        })
        .or_else(|| body.lines().find(|line| !line.trim().is_empty()))
        .unwrap_or("");
    line.trim().chars().take(240).collect()
}

pub(super) fn search(
    index: &Index,
    query: &SearchQuery,
    limit: usize,
) -> Result<Vec<Hit>, WikiError> {
    let words = words(&query.text);
    if words.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }
    let (filter, filter_params) = filter_sql(query);
    let sql = format!(
        "SELECT d.rel_path, d.title, d.raw_body, bm25(documents_fts, 5.0, 3.0, 1.0, 2.0)
         FROM documents_fts JOIN documents d ON d.id = documents_fts.rowid
         WHERE documents_fts MATCH ?{filter}
         ORDER BY 4 ASC LIMIT {limit}"
    );
    let mut all = vec![fts_expression(&words)];
    all.extend(filter_params);
    let conn = index.conn()?;
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(all), |row| {
        let raw: f64 = row.get(3)?;
        let strength = raw.abs();
        Ok(Hit {
            path: row.get(0)?,
            title: row.get(1)?,
            score: (strength / (1.0 + strength)) as f32,
            snippet: snippet(&row.get::<_, String>(2)?, &words),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}
