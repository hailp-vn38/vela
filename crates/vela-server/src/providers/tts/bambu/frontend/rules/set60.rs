//! `RULES_SET60` of `vi_rules.py`: stories, administration, chemistry, units, ranges, codes,
//! money and calendar fixes. They run before the math detection.

use std::sync::LazyLock;

use fancy_regex::Captures;

use super::{Rule, group, text, with};

const NUM: &str = r"\d{1,3}(?:\.\d{3})+|\d+(?:,\d+)?";
const DIGITS: [&str; 10] = [
    "không", "một", "hai", "ba", "bốn", "năm", "sáu", "bảy", "tám", "chín",
];
/// Capitals that name a currency, index or road, not a product model.
const NOT_MODEL: &[&str] = &[
    "USD", "VND", "VNĐ", "EUR", "GBP", "JPY", "GDP", "CPI", "TP", "QL", "TL", "KM", "COVID", "SEA",
];
const ELEMENTS: &[&str] = &[
    "H", "He", "Li", "Be", "B", "C", "N", "O", "F", "Ne", "Na", "Mg", "Al", "Si", "P", "S", "Cl",
    "Ar", "K", "Ca", "Sc", "Ti", "V", "Cr", "Mn", "Fe", "Co", "Ni", "Cu", "Zn", "Ga", "Ge", "As",
    "Se", "Br", "Kr", "Rb", "Sr", "Ag", "Sn", "I", "Ba", "Pt", "Au", "Hg", "Pb", "U",
];

pub(super) static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    vec![
        text(r"\[\d{1,3}\]", ""),
        text(r"\bTCN\b", "trước Công nguyên"),
        text(r"\bSCN\b", "sau Công nguyên"),
        text(r"\btr\.\s?(?=\d)", "trang "),
        text(r"\bTX\.?\s+(?=[A-ZĐ])", "thị xã "),
        text(r"\bTP\.\s+(?=[A-ZĐ])", "thành phố "),
        text(r"\s?‰", " phần nghìn"),
        text(r"(\d)\s*~\s*(?=\d)", "${1} đến "),
        text(r"(?i)\b(tăng|giảm|lên|xuống)\s+[+]\s?(?=\d)", "${1} "),
        text(r"(?i)\b(tăng|giảm)\s+[-−]\s?(?=\d)", "${1} "),
        with(r"(?<![\w.])[vV](\d+(?:\.\d+)+)\b", version),
        with(r"\b([A-Z]{2,5}) (\d{3,4})\b(?![.,]\d)", model_number),
        with(
            &format!(r"\$\s?({NUM})\s?(K|M|B)\b"),
            dollars_with_multiplier,
        ),
        with(
            r"\bT([2-7])(?=\s*[,\s]\s*\d{1,2}/\d{1,2}|\s+(?:đến|tới|và|-|–))",
            weekday,
        ),
        text(
            r"(?i)\b(thứ (?:hai|ba|tư|năm|sáu|bảy)|chủ nhật)\s*,\s*(\d{1,2})/(\d{1,2})(?![/\d])",
            "${1}, ngày ${2}/${3}",
        ),
        text(r"\b(\d{1,2})[hH]00\b", "${1} giờ"),
        text(r"(?i)\bhashtag\s+#(?=\w)", "hashtag "),
        text(
            r"(?i)\b(tỷ số|tỉ số|thắng|thua|hòa|hoà)([^.,;!?\d]{0,20}?)(\d{1,2})\s*:\s*(\d{1,2})\b",
            "${1}${2}${3} ${4}",
        ),
        with(
            r"(?<![\w])((?:[A-Z][a-z]?[0-9₀-₉]*){2,})(?![\w])",
            chemistry,
        ),
        // Central Highlands names that SEA-G2P sends to its English engine.
        text(r"\bKon\s+(Tum|Plông|Rẫy)\b", "Con ${1}"),
        text(r"(?i)\bPlei\s?ku\b", "Plây Cu"),
        text(r"\bKrông\b", "Cờ Rông"),
        text(r"\bEa\s+(?=[A-ZĐ])", "Ê A "),
    ]
});

/// `v2.0` → `vê 2 chấm 0`.
fn version(captures: &Captures<'_>) -> String {
    format!(
        "vê {}",
        group(captures, 1)
            .split('.')
            .collect::<Vec<_>>()
            .join(" chấm ")
    )
}

/// `RTX 3060` → `RTX ba không sáu không`.
fn model_number(captures: &Captures<'_>) -> String {
    let name = group(captures, 1);
    if NOT_MODEL.contains(&name) {
        return group(captures, 0).to_owned();
    }
    let digits = group(captures, 2)
        .chars()
        .filter_map(|digit| digit.to_digit(10).map(|value| DIGITS[value as usize]))
        .collect::<Vec<_>>()
        .join(" ");
    format!("{name} {digits}")
}

fn dollars_with_multiplier(captures: &Captures<'_>) -> String {
    let multiplier = match group(captures, 2) {
        "K" => "nghìn",
        "M" => "triệu",
        _ => "tỷ",
    };
    format!("{} {multiplier} đô la", group(captures, 1))
}

fn weekday(captures: &Captures<'_>) -> String {
    match group(captures, 1) {
        "2" => "thứ hai",
        "3" => "thứ ba",
        "4" => "thứ tư",
        "5" => "thứ năm",
        "6" => "thứ sáu",
        _ => "thứ bảy",
    }
    .to_owned()
}

fn letter(character: char) -> &'static str {
    match character {
        'a' => "a",
        'b' => "bê",
        'c' => "xê",
        'd' | 'đ' => "đê",
        'e' => "e",
        'f' => "ép",
        'g' => "giê",
        'h' => "hát",
        'i' | 'y' => "i",
        'j' => "gi",
        'k' => "ca",
        'l' => "lờ",
        'm' => "mờ",
        'n' => "nờ",
        'o' => "ô",
        'p' => "pê",
        'q' => "quy",
        'r' => "rờ",
        's' => "ét",
        't' => "tê",
        'u' => "u",
        'v' => "vê",
        'w' => "vê kép",
        'x' => "ích",
        _ => "dét",
    }
}

/// Replaces subscript digits with plain ones.
pub(super) fn plain_digits(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '₀'..='₉' => char::from_u32(c as u32 - '₀' as u32 + '0' as u32).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// `H₂SO₄` → `hát hai ét ô bốn`-style letters, `NaCl` → `nờ a xê lờ`. Only real element symbols,
/// and only when the token looks like a formula (a count or a two-letter symbol).
fn chemistry(captures: &Captures<'_>) -> String {
    let token = group(captures, 1);
    let mut parts: Vec<(String, String)> = Vec::new();
    for c in token.chars() {
        if c.is_ascii_uppercase() {
            parts.push((c.to_string(), String::new()));
        } else if let Some((symbol, count)) = parts.last_mut() {
            if c.is_ascii_lowercase() && symbol.len() == 1 && count.is_empty() {
                symbol.push(c);
            } else if c.is_ascii_digit() || ('₀'..='₉').contains(&c) {
                count.push(c);
            } else {
                return token.to_owned();
            }
        }
    }
    let known = parts
        .iter()
        .all(|(symbol, count)| ELEMENTS.contains(&symbol.as_str()) && count.chars().count() <= 2);
    let formula = parts
        .iter()
        .any(|(symbol, count)| !count.is_empty() || symbol.len() == 2);
    if !known || !formula {
        return token.to_owned();
    }
    let mut words = Vec::new();
    for (symbol, count) in &parts {
        words.extend(
            symbol
                .chars()
                .map(|c| letter(c.to_ascii_lowercase()).to_owned()),
        );
        if !count.is_empty() {
            words.push(plain_digits(count));
        }
    }
    words.join(" ")
}
