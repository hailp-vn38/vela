//! Reciprocal rank fusion of the lexical and vector rankings, with the
//! weights, top-rank bonus and weak-vector cutoff llm-wiki-rs used.

use super::Hit;

const RRF_K: f32 = 60.0;
/// The lexical list ranks the original query, which counts double.
const LEXICAL_WEIGHT: f32 = 2.0;
const VECTOR_WEIGHT: f32 = 1.0;
const TOP_1_BONUS: f32 = 0.05;
const TOP_2_3_BONUS: f32 = 0.02;
/// A page found only by vector search must be at least this similar.
const WEAK_VECTOR_ONLY_CUTOFF: f32 = 0.565;

struct Fused {
    hit: Hit,
    lexical: bool,
    best_rank: usize,
    best_vector: f32,
}

pub(super) fn fuse(lexical: Vec<Hit>, semantic: Vec<Hit>, limit: usize) -> Vec<Hit> {
    let mut fused: Vec<Fused> = Vec::new();
    for (is_lexical, weight, list) in [
        (true, LEXICAL_WEIGHT, lexical),
        (false, VECTOR_WEIGHT, semantic),
    ] {
        for (rank, hit) in list.into_iter().enumerate() {
            let share = weight / (RRF_K + rank as f32 + 1.0);
            let vector_score = if is_lexical { 0.0 } else { hit.score };
            match fused.iter_mut().find(|seen| seen.hit.path == hit.path) {
                Some(seen) => {
                    seen.hit.score += share;
                    seen.lexical |= is_lexical;
                    seen.best_rank = seen.best_rank.min(rank);
                    seen.best_vector = seen.best_vector.max(vector_score);
                }
                None => fused.push(Fused {
                    hit: Hit {
                        score: share,
                        ..hit
                    },
                    lexical: is_lexical,
                    best_rank: rank,
                    best_vector: vector_score,
                }),
            }
        }
    }
    let mut hits: Vec<Hit> = fused
        .into_iter()
        .filter(|entry| entry.lexical || entry.best_vector >= WEAK_VECTOR_ONLY_CUTOFF)
        .map(|mut entry| {
            if entry.lexical {
                entry.hit.score += match entry.best_rank {
                    0 => TOP_1_BONUS,
                    1 | 2 => TOP_2_3_BONUS,
                    _ => 0.0,
                };
            }
            entry.hit
        })
        .collect();
    hits.sort_by(|a, b| b.score.total_cmp(&a.score));
    hits.truncate(limit);
    hits
}

#[cfg(test)]
#[path = "rrf_tests.rs"]
mod tests;
