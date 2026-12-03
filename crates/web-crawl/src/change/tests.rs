use super::visible_text;

#[test]
fn visible_text_uses_the_first_matching_content_area_and_skips_non_content_elements() {
    let text = visible_text(
        concat!(
            "<head><title>outside</title></head>",
            "<main> visible <b>words</b> <script>secret()</script>",
            "<style>.hidden{}</style><noscript>fallback</noscript></main>",
            "<article>lower priority</article>"
        ),
        None,
    );

    assert_eq!(text, "visible words");
}

#[test]
fn visible_text_handles_deeply_nested_markup() {
    let html = format!(
        "<main>{}<script>hidden()</script>deep{}</main>",
        "<div>a ".repeat(2_000),
        "</div>".repeat(2_000)
    );
    let text = visible_text(&html, None);
    assert!(text.ends_with("a deep"));
    assert!(!text.contains("hidden"));
}
