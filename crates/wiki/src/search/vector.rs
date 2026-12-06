//! Cosine search over chunk vectors; only chunks already embedded take part.

use super::{Hit, SearchQuery, filter_sql};
use crate::WikiError;
use crate::index::{Index, encode_f32_blob};
use rusqlite::params_from_iter;
use rusqlite::types::Value;

/// Cosine similarity below this is noise (the floor llm-wiki-rs used).
const MIN_SIMILARITY: f64 = 0.535;

pub(super) fn search(
    index: &Index,
    query: &SearchQuery,
    limit: usize,
) -> Result<Vec<Hit>, WikiError> {
    if query.text.trim().is_empty() || limit == 0 {
        return Ok(Vec::new());
    }
    let embedder = index.embedder();
    let vector = embedder
        .embed(std::slice::from_ref(&query.text))?
        .into_iter()
        .next()
        .ok_or_else(|| WikiError::Embed("embedder returned no vector".into()))?;
    let (filter, filter_params) = filter_sql(query);
    let sql = format!(
        "SELECT d.rel_path, d.title, c.chunk_text, vec_cosine_sim(v.embedding_blob, ?) AS sim
         FROM chunk_vectors v
         JOIN content_chunks c ON c.id = v.chunk_id
         JOIN documents d ON d.id = v.document_id
         WHERE v.dimensions = ?{filter}
         ORDER BY sim DESC"
    );
    let mut params = vec![
        Value::Blob(encode_f32_blob(&vector)),
        Value::Integer(vector.len() as i64),
    ];
    params.extend(filter_params.into_iter().map(Value::Text));
    let conn = index.conn()?;
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(params), |row| {
        Ok((
            Hit {
                path: row.get(0)?,
                title: row.get(1)?,
                score: row.get::<_, f64>(3)? as f32,
                snippet: row.get::<_, String>(2)?.trim().chars().take(240).collect(),
            },
            row.get::<_, f64>(3)?,
        ))
    })?;
    let mut hits: Vec<Hit> = Vec::new();
    for row in rows {
        let (hit, similarity) = row?;
        if similarity >= MIN_SIMILARITY && !hits.iter().any(|seen| seen.path == hit.path) {
            hits.push(hit);
            if hits.len() == limit {
                break;
            }
        }
    }
    Ok(hits)
}
