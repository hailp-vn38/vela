//! `RULES_EARLY` and `RULES` of `vi_rules.py`: numbers, dates, money and codes.

use std::sync::LazyLock;

use fancy_regex::Captures;

use super::{Rule, group, text, with};

const NUM: &str = r"\d{1,3}(?:\.\d{3})+|\d+(?:,\d+)?";
const MAGNITUDE: &str = "(?:triệu|tỷ|tỉ|nghìn|ngàn|trăm|giờ|tiếng|phút|ngày|tháng|năm|cân|ký|kg|lít|mét|km|cốc|chén|bát)";

/// Roman numerals after a word, longest first so `XVIII` is not read as `XV` + `III`.
const ROMAN: &[(&str, u32)] = &[
    ("XVIII", 18),
    ("VIII", 8),
    ("XIII", 13),
    ("XVII", 17),
    ("III", 3),
    ("VII", 7),
    ("XII", 12),
    ("XIV", 14),
    ("XVI", 16),
    ("XIX", 19),
    ("XXI", 21),
    ("II", 2),
    ("IV", 4),
    ("VI", 6),
    ("IX", 9),
    ("XI", 11),
    ("XV", 15),
    ("XX", 20),
];

/// Indexes of the score, "khoảng 1/2" and "3x" rules: a formula reads those characters itself.
pub(super) const SKIPPED_IN_MATH: [usize; 3] = [4, 7, 13];

pub(super) static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    let roman = ROMAN
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>()
        .join("|");
    vec![
        text(r"\bsố\s*#\s?", "số "),
        text(r"(?<![\w])(\d+),(\d+)\s?tr(?![\w])", "${1},${2} triệu"),
        text(r"(?<![\w.,])(\d+),(\d{3})(?![\d.,])", "${1} phẩy ${2}"),
        with(
            r"\b(?:0\d{2,3}|1[89]00)[\s.]?\d{3,4}(?:[\s.]?\d{3,4})?\b",
            phone,
        ),
        text(
            r"(?i)\b(tỷ số|tỉ số|thắng|thua|hòa|hoà)([^.,;!?\d]{0,20}?)(\d{1,2})\s*[-–]\s*(\d{1,2})\b",
            "${1}${2}${3} ${4}",
        ),
        text(r"\bU\s?(\d)(\d)\b", "U ${1} ${2}"),
        text(
            r"\b(đến|từ|trước|sau|hết|tới|vào|hạn)\s+(\d{1,2})/(\d{1,2})(?![/\d])",
            "${1} ngày ${2}/${3}",
        ),
        with(
            r"\b(khoảng|gần|chừng|chiếm|còn|tới|chỉ|là|có)\s+(\d{1,2})/(\d{1,2})(?![/\d])(?!\s*(?:năm|\d))",
            approximate_fraction,
        ),
        text(r"\bQL\s?(?=\d)", "quốc lộ "),
        text(r"\bTL\s?(?=\d)", "tỉnh lộ "),
        text(r"\bSG\b", "Sài Gòn"),
        with(&format!(r"(?<=[A-ZÀ-Ỹa-zà-ỹ] )({roman})\b"), roman_number),
        with(&format!(r"(?<![\w.,])({NUM})\s?[kK](?![\w])"), thousands),
        text(r"(?<![\w.,])(\d+)\s?[xX](?![\w\d])", "${1} lần"),
        text(r"#\s?(\d+)", "số ${1}"),
        with(
            &format!(r"(?<![\w/])(\d{{1,2}})/(\d{{1,2}})\s+(?={MAGNITUDE}(?![\w]))"),
            fraction,
        ),
        text(r"\b[Qq]([1-4])\s?/\s?(\d{4})\b", "quý ${1} năm ${2}"),
        text(r"\b[Qq]([1-4])\b", "quý ${1}"),
        text(&format!(r"\$\s?({NUM})"), "${1} đô la"),
        text(r"(?<=\d)\s?(?:USD|usd)\b|\bUSD\b", " đô la"),
    ]
});

/// Hotline and phone numbers: digit by digit, each written group a pause.
fn phone(captures: &Captures<'_>) -> String {
    group(captures, 0)
        .split(|c: char| c.is_whitespace() || c == '.')
        .filter(|part| !part.is_empty())
        .map(|part| part.chars().map(String::from).collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join(", ")
}

fn approximate_fraction(captures: &Captures<'_>) -> String {
    let (numerator, denominator) = (group(captures, 2), group(captures, 3));
    let reading = if (numerator, denominator) == ("1", "2") {
        "nửa".to_owned()
    } else {
        format!("{numerator} phần {denominator}")
    };
    format!("{} {reading}", group(captures, 1))
}

fn roman_number(captures: &Captures<'_>) -> String {
    let name = group(captures, 1);
    ROMAN
        .iter()
        .find(|(roman, _)| *roman == name)
        .map_or_else(|| name.to_owned(), |(_, value)| value.to_string())
}

/// `1/2 triệu` → `nửa triệu`, `2/3 tỷ` → `2 phần 3 tỷ`.
fn fraction(captures: &Captures<'_>) -> String {
    let parse = |index| group(captures, index).parse::<u32>().unwrap_or_default();
    let (numerator, denominator) = (parse(1), parse(2));
    if (numerator, denominator) == (1, 2) {
        "nửa ".to_owned()
    } else {
        format!("{numerator} phần {denominator} ")
    }
}

/// `1.500k` / `50k` / `2,5k`: the value times a thousand, written the Vietnamese way.
fn thousands(captures: &Captures<'_>) -> String {
    let written = group(captures, 1);
    let plain = if written.contains(',') {
        written.replace('.', "").replace(',', ".")
    } else {
        written.replace('.', "")
    };
    let Ok(value) = plain.parse::<f64>() else {
        return group(captures, 0).to_owned();
    };
    format_vietnamese(value * 1000.0)
}

/// Whole numbers get `.` thousands separators; others a `,` decimal mark, three places at most.
pub(super) fn format_vietnamese(value: f64) -> String {
    if (value - value.round()).abs() < 1e-9 {
        let digits = format!("{}", value.round() as i64);
        let (sign, digits) = digits
            .strip_prefix('-')
            .map_or(("", digits.as_str()), |rest| ("-", rest));
        let mut grouped = String::new();
        for (index, digit) in digits.chars().enumerate() {
            if index > 0 && (digits.len() - index) % 3 == 0 {
                grouped.push('.');
            }
            grouped.push(digit);
        }
        return format!("{sign}{grouped}");
    }
    format!("{value:.3}")
        .trim_end_matches('0')
        .replace('.', ",")
}
