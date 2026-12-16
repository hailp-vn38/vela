//! Sentence chunks for synthesis: port of the reference `text_tools.split_sentences` (Vietnamese).
//!
//! A sentence under five words is read together with the next one (or the previous one at the end
//! of the text): on its own the model can make it sound distorted. A piece longer than
//! [`MAX_CHARS`] is cut again at a comma, else at a space.

use std::sync::LazyLock;

use fancy_regex::Regex;

const MAX_CHARS: usize = 400;
const MIN_WORDS: usize = 5;

static SENTENCE_END: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?<=[.!?…])\s+|(?<=[。！？；])\s*|\n+").expect("valid sentence regex")
});
/// "TP." "ThS." "Q." "v.v." do not end a sentence.
static ABBREVIATION: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?:^|\s)(?:[A-ZĐ][A-Za-z]{0,3}|[a-z]{1,2})\.$")
        .expect("valid abbreviation regex")
});

/// Byte ranges of the sentence boundaries in `text`.
fn boundaries(text: &str) -> Vec<(usize, usize)> {
    SENTENCE_END
        .find_iter(text)
        .filter_map(Result::ok)
        .filter(|found| {
            let blank = found.as_str().trim_matches([' ', '\t']).is_empty();
            !(blank
                && !found.as_str().contains('\n')
                && ABBREVIATION.is_match(&text[..found.start()]))
        })
        .map(|found| (found.start(), found.end()))
        .collect()
}

/// The byte offset just past the last `needle` that starts before char `limit`, if any is after
/// the first character.
fn cut_before(chars: &[char], limit: usize, needles: &[char]) -> Option<usize> {
    let position = chars[..limit.min(chars.len())]
        .iter()
        .rposition(|c| needles.contains(c))?;
    (position > 0).then_some(position)
}

pub(super) fn split_sentences(text: &str) -> Vec<String> {
    let text = text.trim();
    let mut pieces = Vec::new();
    let mut start = 0;
    for (end, next) in boundaries(text) {
        pieces.push(&text[start..end]);
        start = next;
    }
    pieces.push(&text[start..]);

    let mut out: Vec<String> = Vec::new();
    let mut carry = String::new();
    for piece in pieces {
        let piece = piece.trim();
        if piece.is_empty() {
            continue;
        }
        let mut piece = if carry.is_empty() {
            piece.to_owned()
        } else {
            format!("{carry} {piece}").trim().to_owned()
        };
        if piece.split_whitespace().count() < MIN_WORDS {
            carry = piece;
            continue;
        }
        carry.clear();
        loop {
            let chars: Vec<char> = piece.chars().collect();
            if chars.len() <= MAX_CHARS {
                break;
            }
            let Some(cut) = cut_before(&chars, MAX_CHARS, &[',', '，', '、'])
                .or_else(|| cut_before(&chars, MAX_CHARS, &[' ']))
            else {
                break;
            };
            out.push(chars[..=cut].iter().collect::<String>().trim().to_owned());
            piece = chars[cut + 1..]
                .iter()
                .collect::<String>()
                .trim()
                .to_owned();
        }
        if !piece.ends_with(|c: char| ".!?…,;:。！？；，、\"'”’)".contains(c)) {
            piece.push('.');
        }
        out.push(piece);
    }
    if !carry.is_empty() {
        match out.last_mut() {
            Some(last) => {
                last.push(' ');
                last.push_str(&carry);
            }
            None => out.push(carry),
        }
    }
    out
}
