//! Bộ phân tích thẻ và thuộc tính HTML, làm sạch thẻ nhiễu (thuần Rust).

use super::text::decode_html_entities;

fn is_tag_boundary(b: Option<u8>) -> bool {
    matches!(b, None | Some(b' ' | b'\t' | b'\r' | b'\n' | b'>' | b'/'))
}

fn find_tag_end(html: &str, start: usize) -> Option<usize> {
    html[start..].find('>').map(|i| start + i + 1)
}

/// Xóa comment HTML `<!-- ... -->`.
pub fn remove_html_comments(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start + 4..].find("-->") {
            rest = &rest[start + 4 + end + 3..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

/// Xóa mọi khối `<tag ...>...</tag>` (có tính độ sâu lồng nhau).
pub fn remove_tag_blocks(html: &str, tag: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let open_pat = format!("<{tag}");
    let close_pat = format!("</{tag}");
    let mut out = String::with_capacity(html.len());
    let mut cursor = 0usize;

    while cursor < html.len() {
        let Some(rel) = lower[cursor..].find(&open_pat) else {
            out.push_str(&html[cursor..]);
            break;
        };
        let start = cursor + rel;
        if !is_tag_boundary(bytes.get(start + open_pat.len()).copied()) {
            out.push_str(&html[cursor..start + open_pat.len()]);
            cursor = start + open_pat.len();
            continue;
        }
        out.push_str(&html[cursor..start]);
        let Some(mut scan) = find_tag_end(&lower, start) else {
            break;
        };
        if lower[start..scan].trim_end().ends_with("/>") {
            cursor = scan;
            continue;
        }
        let mut depth = 1usize;
        while depth > 0 && scan < html.len() {
            let next_open = lower[scan..].find(&open_pat).map(|i| scan + i);
            let next_close = lower[scan..].find(&close_pat).map(|i| scan + i);
            match (next_open, next_close) {
                (Some(o), Some(c)) if o < c => {
                    if is_tag_boundary(bytes.get(o + open_pat.len()).copied()) {
                        if let Some(end_o) = find_tag_end(&lower, o) {
                            if !lower[o..end_o].trim_end().ends_with("/>") {
                                depth += 1;
                            }
                            scan = end_o;
                            continue;
                        }
                    }
                    scan = o + open_pat.len();
                }
                (_, Some(c)) => {
                    if is_tag_boundary(bytes.get(c + close_pat.len()).copied()) {
                        depth -= 1;
                        scan = find_tag_end(&lower, c).unwrap_or(html.len());
                    } else {
                        scan = c + close_pat.len();
                    }
                }
                _ => {
                    scan = html.len();
                    break;
                }
            }
        }
        cursor = scan;
    }
    out
}

/// Tìm các phần tử `<tag ...>inner</tag>` (trả về `(open_tag_attrs, inner_html)`).
pub fn find_elements(html: &str, tag: &str) -> Vec<(String, String)> {
    let lower = html.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let open_pat = format!("<{tag}");
    let close_pat = format!("</{tag}");
    let mut results = Vec::new();
    let mut cursor = 0usize;

    while cursor < html.len() {
        let Some(rel) = lower[cursor..].find(&open_pat) else {
            break;
        };
        let start = cursor + rel;
        if !is_tag_boundary(bytes.get(start + open_pat.len()).copied()) {
            cursor = start + open_pat.len();
            continue;
        }
        let Some(open_end) = find_tag_end(&lower, start) else {
            break;
        };
        let open_tag = html[start + open_pat.len()..open_end - 1].to_string();
        if open_tag.trim_end().ends_with('/') {
            results.push((open_tag, String::new()));
            cursor = open_end;
            continue;
        }
        let mut scan = open_end;
        let mut depth = 1usize;
        let mut close_start = html.len();
        let mut after_close = html.len();
        while depth > 0 && scan < html.len() {
            let next_open = lower[scan..].find(&open_pat).map(|i| scan + i);
            let next_close = lower[scan..].find(&close_pat).map(|i| scan + i);
            match (next_open, next_close) {
                (Some(o), Some(c)) if o < c => {
                    if is_tag_boundary(bytes.get(o + open_pat.len()).copied()) {
                        if let Some(end_o) = find_tag_end(&lower, o) {
                            if !lower[o..end_o].trim_end().ends_with("/>") {
                                depth += 1;
                            }
                            scan = end_o;
                            continue;
                        }
                    }
                    scan = o + open_pat.len();
                }
                (_, Some(c)) => {
                    if is_tag_boundary(bytes.get(c + close_pat.len()).copied()) {
                        depth -= 1;
                        close_start = c;
                        after_close = find_tag_end(&lower, c).unwrap_or(html.len());
                        scan = after_close;
                    } else {
                        scan = c + close_pat.len();
                    }
                }
                _ => break,
            }
        }
        let inner = html[open_end..close_start].to_string();
        results.push((open_tag, inner));
        cursor = after_close;
    }
    results
}

/// Lấy giá trị thuộc tính `attr="..."` hoặc `attr='...'` từ chuỗi thuộc tính của thẻ.
pub fn get_attr(attrs: &str, name: &str) -> Option<String> {
    let lower = attrs.to_ascii_lowercase();
    let mut search_from = 0usize;
    while search_from < lower.len() {
        let Some(rel) = lower[search_from..].find(name) else {
            break;
        };
        let pos = search_from + rel;
        let before_ok = pos == 0
            || matches!(
                lower.as_bytes()[pos - 1],
                b' ' | b'\t' | b'\r' | b'\n' | b'"' | b'\''
            );
        let after_name = &attrs[pos + name.len()..];
        let trimmed = after_name.trim_start();
        if !before_ok || !trimmed.starts_with('=') {
            search_from = pos + name.len();
            continue;
        }
        let val_part = trimmed[1..].trim_start();
        let val = if let Some(rest) = val_part.strip_prefix('"') {
            rest.split('"').next().unwrap_or("")
        } else if let Some(rest) = val_part.strip_prefix('\'') {
            rest.split('\'').next().unwrap_or("")
        } else {
            val_part.split_whitespace().next().unwrap_or("")
        };
        return Some(decode_html_entities(val.trim()));
    }
    None
}

/// Tìm tất cả các thẻ đơn/mở `<tag ...>` và trả về chuỗi thuộc tính bên trong.
pub fn find_open_tags(html: &str, tag: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let pat = format!("<{tag}");
    let mut out = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel) = lower[cursor..].find(&pat) {
        let start = cursor + rel;
        if !is_tag_boundary(bytes.get(start + pat.len()).copied()) {
            cursor = start + pat.len();
            continue;
        }
        let Some(end) = find_tag_end(&lower, start) else {
            break;
        };
        out.push(html[start + pat.len()..end - 1].to_string());
        cursor = end;
    }
    out
}

/// Làm sạch các thẻ nhiễu (script, style, svg, nav, footer, form, iframe, button).
pub fn clean_noise_tags(html: &str) -> String {
    let mut cleaned = remove_html_comments(html);
    for noisy in [
        "script", "style", "noscript", "svg", "nav", "footer", "aside", "form", "iframe", "button",
    ] {
        cleaned = remove_tag_blocks(&cleaned, noisy);
    }
    cleaned
}
