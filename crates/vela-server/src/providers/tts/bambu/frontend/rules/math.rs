//! Math mode of `vi_rules.py`: sentences with formulas read their symbols, and skip the everyday
//! readings `3x → ba lần` and `hơn 1/2 → nửa`.

use std::sync::LazyLock;

use fancy_regex::Captures;

use super::{Rule, group, set60::plain_digits, text, with};

const FUNCTIONS: &str = "(?:sin|cos|tan|tg|cot|cotg|ln|lg|exp)";

static SIGNATURE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"\b[Pp]hân số\b|\b[a-zA-Z]'\(|[=≥≤≠√∑∫^⁰¹²³⁴⁵⁶⁷⁸⁹₀₁₂₃₄₅₆₇₈₉]|\b[a-zA-Z]\([a-zA-Z0-9]\)|[a-zA-Z]\s*[+×÷*/]\s*[a-zA-Z0-9]|\d\s*[+×÷*]\s*\d",
    )
    .expect("valid math signature")
});

pub(super) fn is_math(text: &str) -> bool {
    SIGNATURE.is_match(text)
}

pub(super) static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    vec![
        with(
            r"\blog[_ ]?([₀-₉]+|_?\d+|_?[a-z])\s*\(?\s*([\w.,]+)\s*\)?",
            logarithm,
        ),
        text(r"\blog\b", "lô ga"),
        text(r"\bln\b", "lô ga nê pe"),
        with(r"([a-zA-Z])([₀-₉]+)", subscript),
        with(r"[⁰¹⁴-⁹]+", superscript),
        text(
            r"(?<![\w])([a-zA-Z])'\(([a-zA-Z0-9])\)",
            "${1} phẩy của ${2}",
        ),
        text(r"(?<![\w])([a-zA-Z])\(([a-zA-Z0-9])\)", "${1} của ${2}"),
        text(
            &format!(r"\b({FUNCTIONS})\s*\(([^()]{{1,12}})\)"),
            "${1} ${2}",
        ),
        text(&format!(r"\b({FUNCTIONS})\s*(?=[\w(])"), "${1} "),
        text(r"(?<![\w.,])(\d+)([a-zA-Z])(?![a-zA-Z])", "${1} ${2}"),
        text(r"(?<=[\w)²³])\s+[-−–]\s+(?=[\w(√])", " trừ "),
        text(r"(?<=[=(+×÷,])\s*[-−]\s*(?=[\w√])", " âm "),
        text(r"\.\.\.|…", " ba chấm "),
        text(r"√\s*\(?([\w.,]+)\)?", "căn bậc hai của ${1}"),
        text(r"(?<![\w/])(\d{1,3})/(\d{1,3})(?![/\d])", "${1} phần ${2}"),
        text(r"\)\s*\(", ") nhân ("),
    ]
});

/// `log₂8` → `lô ga cơ số 2 của 8`.
fn logarithm(captures: &Captures<'_>) -> String {
    let base = plain_digits(group(captures, 1));
    format!(
        "lô ga cơ số {} của {}",
        base.trim_start_matches('_'),
        group(captures, 2)
    )
}

/// `x₁` → `x 1`.
fn subscript(captures: &Captures<'_>) -> String {
    format!(
        "{} {}",
        group(captures, 1),
        plain_digits(group(captures, 2))
    )
}

/// `x⁴` → `x^4` (², ³ are left to the normalizer).
fn superscript(captures: &Captures<'_>) -> String {
    let digits: String = group(captures, 0)
        .chars()
        .map(|c| match c {
            '⁰' => '0',
            '¹' => '1',
            '⁴' => '4',
            '⁵' => '5',
            '⁶' => '6',
            '⁷' => '7',
            '⁸' => '8',
            '⁹' => '9',
            _ => c,
        })
        .collect();
    format!("^{digits}")
}
