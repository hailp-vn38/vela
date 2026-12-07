use super::*;

fn hit(path: &str, score: f32) -> Hit {
    Hit {
        path: path.into(),
        title: String::new(),
        score,
        snippet: String::new(),
    }
}

fn paths(hits: &[Hit]) -> Vec<&str> {
    hits.iter().map(|hit| hit.path.as_str()).collect()
}

#[test]
fn weak_vector_only_hits_are_dropped() {
    let fused = fuse(
        vec![hit("wiki/lex.md", 0.9)],
        vec![hit("wiki/strong.md", 0.9), hit("wiki/weak.md", 0.55)],
        10,
    );
    assert_eq!(paths(&fused), ["wiki/lex.md", "wiki/strong.md"]);
}

#[test]
fn a_page_in_both_lists_ranks_first() {
    let fused = fuse(
        vec![hit("wiki/a.md", 0.5), hit("wiki/b.md", 0.4)],
        vec![hit("wiki/b.md", 0.9)],
        10,
    );
    assert_eq!(paths(&fused), ["wiki/b.md", "wiki/a.md"]);
}
