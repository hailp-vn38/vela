use super::{MAX_NESTING_DEPTH, exceeds_nesting_limit};

fn too_deep(html: &str) -> bool {
    exceeds_nesting_limit(html, MAX_NESTING_DEPTH)
}

#[test]
fn deep_element_nesting_is_rejected() {
    let html = format!("<body>{}x", "<div>".repeat(600));
    assert!(too_deep(&html));
    let shallow = format!("<body>{}x", "<div>".repeat(400));
    assert!(!too_deep(&shallow));
}

#[test]
fn long_flat_pages_with_optional_end_tags_are_accepted() {
    let html = format!(
        "<html><body><ul>{}</ul>{}<table>{}</table><br><img src=x>",
        "<li><p>item <b>bold</b> <a href=/x>link</a>".repeat(2_000),
        "<p>paragraph<div>block</div>".repeat(2_000),
        "<tr><td>a<td>b".repeat(2_000),
    );
    assert!(!too_deep(&html));
}

#[test]
fn raw_text_and_comments_are_not_counted() {
    let html = format!(
        "<script>{}</SCRIPT><style>{}</style><!-- {} --><textarea>{}</textarea>",
        "<div>".repeat(1_000),
        "<div>".repeat(1_000),
        "<div>".repeat(1_000),
        "<div>".repeat(1_000),
    );
    assert!(!too_deep(&html));
}

#[test]
fn self_closing_counts_only_inside_svg_and_math() {
    let icons = format!("<svg>{}</svg>", "<path d='M0'/><g/>".repeat(2_000)).repeat(10);
    assert!(!too_deep(&icons));

    let html_self_closing = format!("<body>{}", "<div/>".repeat(600));
    assert!(too_deep(&html_self_closing));

    let breakout = format!("<svg>{}", "<div/>".repeat(600));
    assert!(too_deep(&breakout));
}
