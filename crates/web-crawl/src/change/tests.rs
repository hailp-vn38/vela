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
