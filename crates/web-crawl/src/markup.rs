//! Linear pre-check of element nesting before a page reaches the HTML parser.
//!
//! html5ever scans its stack of open elements for most start tags, so parse time grows with
//! nesting depth times tag count. A hostile page made of nested `<div>`s can keep the parser busy
//! for minutes within the body size limit. Browsers cap tree depth at 512; pages deeper than that
//! are rejected here instead of parsed.

/// Same depth Chromium's HTML parser allows before it stops nesting.
pub(crate) const MAX_NESTING_DEPTH: usize = 512;

const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr", "keygen", "frame", "basefont", "bgsound",
];

/// Raw-text elements whose content is not markup.
const RAW_TEXT: &[&str] = &[
    "script", "style", "textarea", "title", "xmp", "iframe", "noembed", "noframes", "noscript",
];

/// Elements that end an open `<p>` when they start.
const CLOSES_P: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "details",
    "div",
    "dl",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hgroup",
    "hr",
    "li",
    "main",
    "menu",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "table",
    "ul",
    "dd",
    "dt",
];

/// Elements whose end tag is optional when a sibling of the same kind starts.
const SIBLING_CLOSES: &[&str] = &[
    "li", "dt", "dd", "option", "optgroup", "tr", "td", "th", "rb", "rt", "rp",
];

/// HTML elements that leave `svg`/`math` content, where `/>` stops meaning self-closing.
const FOREIGN_BREAKOUT: &[&str] = &[
    "b",
    "big",
    "blockquote",
    "body",
    "br",
    "center",
    "code",
    "dd",
    "div",
    "dl",
    "dt",
    "em",
    "embed",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "hr",
    "i",
    "img",
    "li",
    "listing",
    "menu",
    "meta",
    "nobr",
    "ol",
    "p",
    "pre",
    "ruby",
    "s",
    "small",
    "span",
    "strike",
    "strong",
    "sub",
    "sup",
    "table",
    "tt",
    "u",
    "ul",
    "var",
];

pub(crate) fn too_deep_error() -> crate::FetchError {
    crate::FetchError::Blocked("markup nesting exceeds the limit".into())
}

fn is_one_of(name: &str, set: &[&str]) -> bool {
    set.iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(name))
}

/// Estimates the open-element depth the parser would reach and reports whether it exceeds `limit`.
///
/// The estimate follows the parser where it matters for depth: void elements, raw text,
/// comments, implied `</p>` and sibling end tags, and `/>` only inside `svg`/`math`. Elsewhere
/// it keeps elements open, so it errs toward a deeper estimate, never a shallower one.
pub(crate) fn exceeds_nesting_limit(html: &str, limit: usize) -> bool {
    let mut stack: Vec<&str> = Vec::new();
    // Index of the outermost open `svg`/`math`, kept so each tag costs O(1) outside end tags.
    let mut foreign_root: Option<usize> = None;
    let mut position = 0;
    while let Some(offset) = html[position..].find('<') {
        let start = position + offset;
        let rest = &html[start..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            match comment.find("-->") {
                Some(end) => position = start + 4 + end + 3,
                None => return false,
            }
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            match rest.find('>') {
                Some(end) => position = start + end + 1,
                None => return false,
            }
            continue;
        }

        let closing = rest.starts_with("</");
        let name_start = start + if closing { 2 } else { 1 };
        let name_len = html[name_start..]
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'-' || *byte == b':')
            .count();
        if name_len == 0 || !html.as_bytes()[name_start].is_ascii_alphabetic() {
            position = start + 1;
            continue;
        }
        let name = &html[name_start..name_start + name_len];
        let Some(tag_len) = html[name_start + name_len..].find('>') else {
            return false;
        };
        let tag_end = name_start + name_len + tag_len;
        position = tag_end + 1;

        if closing {
            if let Some(index) = stack
                .iter()
                .rposition(|open| open.eq_ignore_ascii_case(name))
            {
                stack.truncate(index);
                foreign_root = foreign_root.filter(|root| *root < stack.len());
            }
            continue;
        }
        if is_one_of(name, VOID) {
            continue;
        }

        if let Some(root) = foreign_root
            && is_one_of(name, FOREIGN_BREAKOUT)
        {
            stack.truncate(root);
            foreign_root = None;
        }
        let in_foreign = foreign_root.is_some();
        if in_foreign && html[..tag_end].ends_with('/') {
            continue;
        }
        if is_one_of(name, CLOSES_P)
            && stack
                .last()
                .is_some_and(|open| open.eq_ignore_ascii_case("p"))
        {
            stack.pop();
        }
        if name.eq_ignore_ascii_case("tr")
            && stack
                .last()
                .is_some_and(|open| is_one_of(open, &["td", "th"]))
        {
            stack.pop();
        }
        if is_one_of(name, SIBLING_CLOSES)
            && stack
                .last()
                .is_some_and(|open| open.eq_ignore_ascii_case(name))
        {
            stack.pop();
        }
        if foreign_root.is_none() && is_one_of(name, &["svg", "math"]) {
            foreign_root = Some(stack.len());
        }
        stack.push(name);
        if stack.len() > limit {
            return true;
        }

        if !in_foreign && is_one_of(name, RAW_TEXT) {
            match find_end_tag(&html[position..], name) {
                Some(end) => {
                    position += end;
                }
                None => return false,
            }
        }
    }
    false
}

/// Offset of the `</name` that ends a raw-text element, matched case-insensitively.
fn find_end_tag(text: &str, name: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut search = 0;
    while let Some(offset) = text[search..].find("</") {
        let index = search + offset;
        let candidate = &bytes[index + 2..];
        if candidate.len() >= name.len()
            && candidate[..name.len()].eq_ignore_ascii_case(name.as_bytes())
        {
            return Some(index);
        }
        search = index + 2;
    }
    None
}

#[cfg(test)]
#[path = "markup/tests.rs"]
mod tests;
