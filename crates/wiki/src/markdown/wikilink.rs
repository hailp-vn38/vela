use super::parser::{ExtractedLink, ExtractedLinkType};

/// Parse all `[[...]]` and `![[...]]` occurrences on a single line.
pub fn extract_wikilinks_from_line(line: &str, line_number: usize, out: &mut Vec<ExtractedLink>) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i + 3 < len {
        if bytes[i] == b'[' && bytes[i + 1] == b'[' {
            let is_embed = i > 0 && bytes[i - 1] == b'!';
            let content_start = i + 2;
            let mut close_pos = None;
            let mut j = content_start;
            while j + 1 < len {
                if bytes[j] == b']' && bytes[j + 1] == b']' {
                    close_pos = Some(j);
                    break;
                }
                j += 1;
            }

            if let Some(end) = close_pos {
                if let Some(inner) = line.get(content_start..end)
                    && let Some(extracted) = parse_wikilink_inner(
                        inner,
                        if is_embed {
                            ExtractedLinkType::Embed
                        } else {
                            ExtractedLinkType::WikiLink
                        },
                        line_number,
                    )
                {
                    out.push(extracted);
                }
                i = end + 2;
                continue;
            }
        }
        i += 1;
    }
}

/// Rewrite `[[folder/page|Alias]]` to its visible text (`Alias`, or `page` without an alias) so
/// search does not treat folder names inside link targets as document content.
pub fn strip_wikilink_targets(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(open) = rest.find("[[") {
        let inner_start = open + 2;
        let Some(len) = rest[inner_start..].find("]]") else {
            break;
        };
        let inner = &rest[inner_start..inner_start + len];
        out.push_str(&rest[..open]);
        if inner.contains('\n') {
            out.push_str("[[");
            rest = &rest[inner_start..];
            continue;
        }
        match parse_wikilink_inner(inner, ExtractedLinkType::WikiLink, 0) {
            Some(link) => {
                let visible = link.display_alias.unwrap_or_else(|| {
                    let leaf = link.target_path_spec.rsplit('/').next().unwrap_or_default();
                    leaf.strip_suffix(".md").unwrap_or(leaf).to_string()
                });
                out.push_str(&visible);
            }
            None => out.push_str(inner.trim().trim_start_matches('#')),
        }
        rest = &rest[inner_start + len + 2..];
    }
    out.push_str(rest);
    out
}

fn parse_wikilink_inner(
    inner: &str,
    link_type: ExtractedLinkType,
    line_number: usize,
) -> Option<ExtractedLink> {
    let trimmed = inner.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Handle escaped pipe `\|` inside tables vs standard `|` alias separator
    let normalized_inner = trimmed.replace("\\|", "|");
    let (target_and_heading, display_alias) = match normalized_inner.split_once('|') {
        Some((left, right)) => {
            let alias = right.trim();
            (
                left.trim(),
                if alias.is_empty() {
                    None
                } else {
                    Some(alias.to_string())
                },
            )
        }
        None => (normalized_inner.as_str(), None),
    };

    let (path_spec, target_heading) = match target_and_heading.split_once('#') {
        Some((p, h)) => {
            let heading = h.trim();
            (
                p.trim(),
                if heading.is_empty() {
                    None
                } else {
                    Some(heading.to_string())
                },
            )
        }
        None => (target_and_heading.trim(), None),
    };

    // Ignore same-file heading anchors like `[[#Section]]` for cross-file graph edges
    if path_spec.is_empty() {
        return None;
    }

    Some(ExtractedLink {
        raw_target: trimmed.to_string(),
        target_path_spec: path_spec.replace('\\', "/"),
        target_heading,
        display_alias,
        link_type,
        line_number,
    })
}
