//! Text helpers: Vietnamese folding, slugs, topic folders.

/// Fold a Vietnamese diacritic character to its ASCII equivalent (`đ -> d`, `ă/â -> a`, etc.).
pub fn fold_vietnamese(c: char) -> char {
    const GROUPS: [(&str, char); 7] = [
        ("àáảãạăằắẳẵặâầấẩẫậÀÁẢÃẠĂẰẮẲẴẶÂẦẤẨẪẬ", 'a'),
        ("èéẻẽẹêềếểễệÈÉẺẼẸÊỀẾỂỄỆ", 'e'),
        ("ìíỉĩịÌÍỈĨỊ", 'i'),
        ("òóỏõọôồốổỗộơờớởỡợÒÓỎÕỌÔỒỐỔỖỘƠỜỚỞỠỢ", 'o'),
        ("ùúủũụưừứửữựÙÚỦŨỤƯỪỨỬỮỰ", 'u'),
        ("ỳýỷỹỵỲÝỶỸỴ", 'y'),
        ("đĐ", 'd'),
    ];
    GROUPS
        .iter()
        .find(|(set, _)| set.contains(c))
        .map_or(c, |(_, r)| *r)
}

/// Convert an arbitrary title/string (including Vietnamese diacritics) into a clean `kebab-case` slug
/// truncated to `max` characters.
pub fn slugify(s: &str, max: usize) -> String {
    let mut out = String::new();
    for c in s.chars().map(fold_vietnamese) {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out: String = out.chars().take(max).collect();
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        "untitled".into()
    } else {
        out
    }
}

/// Sanitize a topic folder path inside `sources/` into `<domain>/<topic>` in `kebab-case` (max 2 levels).
pub fn sanitize_topic_folder(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_matches('/')
        .strip_prefix("sources/")
        .unwrap_or(raw.trim().trim_matches('/'));
    let segments: Vec<String> = trimmed
        .split('/')
        .filter(|s| !s.trim().is_empty() && *s != "." && *s != "..")
        .take(2)
        .map(|s| slugify(s, 36))
        .collect();
    if segments.is_empty() {
        "general".to_string()
    } else {
        segments.join("/")
    }
}
