//! Reciprocal rank fusion of the lexical and vector rankings.

use super::Hit;

const RRF_K: f32 = 60.0;

pub(super) fn fuse(lexical: Vec<Hit>, semantic: Vec<Hit>, limit: usize) -> Vec<Hit> {
    let mut fused: Vec<Hit> = Vec::new();
    for list in [lexical, semantic] {
        for (rank, hit) in list.into_iter().enumerate() {
            let share = 1.0 / (RRF_K + rank as f32 + 1.0);
            match fused.iter_mut().find(|seen| seen.path == hit.path) {
                Some(seen) => seen.score += share,
                None => fused.push(Hit {
                    score: share,
                    ..hit
                }),
            }
        }
    }
    fused.sort_by(|a, b| b.score.total_cmp(&a.score));
    fused.truncate(limit);
    fused
}
