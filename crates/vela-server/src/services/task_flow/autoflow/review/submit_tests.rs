use serde_json::{Value, json};
use wiki::{Wiki, WikiConfig};

use super::submit::{Submission, problems};

fn check(submission: Value) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    let wiki = Wiki::builder(WikiConfig::new(dir.path())).open().unwrap();
    for (path, body) in [
        ("sources/a.md", "Risk is 1% per\n  trade, never more.\n"),
        ("wiki/concepts/risk.md", "Risk is 5% per trade.\n"),
    ] {
        wiki.files().write(path, body, None).unwrap();
    }
    let submission: Submission = serde_json::from_value(submission).unwrap();
    problems(&wiki, &submission)
}

fn submission(covered: i64, kind: &str, page: &str, quote: &str) -> Value {
    json!({
        "source": "sources/a.md",
        "sections_total": 2,
        "sections_covered": covered,
        "findings": [{"kind": kind, "page": page, "quote": quote, "detail": "Should be 1%."}],
    })
}

#[test]
fn a_quote_is_looked_up_in_the_file_its_kind_names() {
    let page = "wiki/concepts/risk.md";
    // Line breaks do not matter.
    assert!(
        check(submission(
            1,
            "missing",
            page,
            "Risk is 1% per trade, never more."
        ))
        .is_empty()
    );
    assert!(check(submission(2, "wrong", page, "Risk is 5% per trade.")).is_empty());

    let refused = check(submission(2, "wrong", page, "Risk is 1% per trade"));
    assert!(
        refused[0].contains("not in `wiki/concepts/risk.md`"),
        "{refused:?}"
    );
    let refused = check(submission(
        2,
        "wrong",
        "wiki/none.md",
        "Risk is 5% per trade.",
    ));
    assert!(refused[0].contains("cannot be read"), "{refused:?}");
    let refused = check(submission(
        2,
        "wrong",
        "sources/a.md",
        "Risk is 1% per trade",
    ));
    assert!(refused[0].contains("`page` must be"), "{refused:?}");
    let refused = check(submission(2, "wrong", page, "Risk"));
    assert!(refused[0].contains("12 to 300"), "{refused:?}");
}

#[test]
fn coverage_below_the_total_needs_a_missing_finding() {
    let refused = check(submission(
        1,
        "wrong",
        "wiki/concepts/risk.md",
        "Risk is 5% per trade.",
    ));
    assert!(
        refused[0].contains("report what is `missing`"),
        "{refused:?}"
    );
    let refused = check(json!({
        "source": "sources/a.md", "sections_total": 1, "sections_covered": 3, "findings": [],
    }));
    assert_eq!(refused.len(), 1);
}
