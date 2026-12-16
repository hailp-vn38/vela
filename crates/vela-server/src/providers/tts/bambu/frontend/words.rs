//! Normalized text → words with readings: port of the reference `language.py` (frontend v2 for a
//! Vietnamese utterance, which v3 keeps byte for byte).
//!
//! Every word goes through SEA-G2P on its own. Then diacritic-less words that SEA-G2P read as
//! English but are valid Vietnamese syllables ("bay", "sang") are read as Vietnamese, unless they
//! sit inside `<en>` markup or, for a few guarded words, next to an English word.

use std::sync::LazyLock;

use regex::Regex;

use super::syllable::valid_syllable;

/// Word → IPA. The seam between these rules and the SEA-G2P dictionary.
pub(super) trait Phonemizer: Send {
    /// The reading of `text`, one space-separated IPA word per written word.
    fn phonemize(&self, text: &str) -> String;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Lang {
    Vi,
    En,
    Punct,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Word {
    pub(super) text: String,
    pub(super) phonemes: String,
    pub(super) lang: Lang,
}

const PUNCT: &str = ",.!?;:…—–-()\"'“”‘’";
/// Units SEA-G2P only emits from its English engine.
const EN_ONLY: &[&str] = &[
    "aɪ", "aʊ", "oʊ", "eɪ", "ɔɪ", "ɚ", "ᵻ", "ɾ", "æ", "ʌ", "θ", "ð", "ʒ", "dʒ", "ɪ", "ʊ", "ɑː",
    "ɔː", "iː", "uː", "ɜː", "ɐ", "ɡ",
];
/// Valid Vietnamese syllables that, in Vietnamese text, are mostly English next to English.
const EN_GUARDED: &[&str] = &["the", "by", "buy", "my", "sun", "bin", "to", "pay"];
/// A word SEA-G2P only reads as Vietnamese: it puts the engine in Vietnamese mode.
const VI_ANCHOR: &str = "ở";

static WORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"[\w&&[^_]]+(?:['’][\w&&[^_]]+)*|[,.!?;:…—–()"“”‘’-]"#).expect("valid word regex")
});
static EN_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"</?en>").expect("valid tag regex"));
static VI_DIACRITICS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[àáảãạăằắẳẵặâầấẩẫậèéẻẽẹêềếểễệìíỉĩịòóỏõọôồốổỗộơờớởỡợùúủũụưừứửữựỳýỷỹỵđ]")
        .expect("valid diacritic regex")
});
static VI_ASCII_SYLLABLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:ngh|ng|nh|ch|tr|th|ph|kh|gh|gi|qu|[bcdghklmnpqrstvx])?(?:[aeiouy]{1,3})(?:ng|nh|ch|[cmnpt]|[iyuo])?$",
    )
    .expect("valid syllable regex")
});

fn is_punct(token: &str) -> bool {
    let mut chars = token.chars();
    matches!((chars.next(), chars.next()), (Some(c), None) if PUNCT.contains(c))
}

fn has_english_unit(phonemes: &str) -> bool {
    EN_ONLY.iter().any(|unit| phonemes.contains(unit))
}

fn word_language(word: &str, phonemes: &str) -> Lang {
    if is_punct(word) {
        return Lang::Punct;
    }
    let lower = word.to_lowercase();
    if VI_DIACRITICS.is_match(&lower) {
        Lang::Vi
    } else if has_english_unit(phonemes) {
        Lang::En
    } else if VI_ASCII_SYLLABLE.is_match(&lower) {
        Lang::Vi
    } else {
        Lang::En
    }
}

/// Tokens of the normalized text, each with an "inside `<en>…</en>`" flag. The tags are markup.
fn marked_tokens(normalized: &str) -> Vec<(&str, bool)> {
    let mut tokens = Vec::new();
    let mut inside = false;
    let mut start = 0;
    for tag in EN_TAG.find_iter(normalized) {
        tokens.extend(
            WORD.find_iter(&normalized[start..tag.start()])
                .map(|found| (found.as_str(), inside)),
        );
        inside = tag.as_str() == "<en>";
        start = tag.end();
    }
    tokens.extend(
        WORD.find_iter(&normalized[start..])
            .map(|found| (found.as_str(), inside)),
    );
    tokens
}

/// Vietnamese reading of a diacritic-less valid syllable, read after the Vietnamese anchor word.
/// No diacritic and no stop coda means tone ngang, so a guessed tone mark is dropped. None when the
/// engine still answers in English units: the word then keeps its first reading.
fn vi_reading(token: &str, g2p: &dyn Phonemizer) -> Option<String> {
    if let Some(rest) = token.strip_prefix('p')
        && !token.starts_with("ph")
    {
        // Loan onset p- has no Vietnamese entry: read the b- syllable and swap the onset back.
        let reading = vi_reading(&format!("b{rest}"), g2p)?;
        return reading.strip_prefix('b').map(|rest| format!("p{rest}"));
    }
    let both = g2p.phonemize(&format!("{VI_ANCHOR} {token}"));
    let words: Vec<&str> = both.split_whitespace().collect();
    let anchor = g2p.phonemize(VI_ANCHOR);
    if words.len() != 2 || words[0] != anchor.trim() {
        return None;
    }
    let mut reading = String::new();
    let mut chars = words[1].chars().peekable();
    while let Some(c) = chars.next() {
        let toned_sac = c == 'ɜ' && chars.peek() != Some(&'ː');
        if !matches!(c, '2' | '4' | '5' | '6') && !toned_sac {
            reading.push(c);
        }
    }
    (!has_english_unit(&reading)).then_some(reading)
}

fn foreign(word: &Word, in_span: bool) -> bool {
    in_span || (word.lang == Lang::En && !valid_syllable(&word.text.to_lowercase()))
}

fn promotable(words: &[Word], spans: &[bool], index: usize) -> bool {
    let word = &words[index];
    let text = word.text.as_str();
    if word.lang != Lang::En
        || spans[index]
        || !text.chars().all(|c| c.is_ascii_alphabetic())
        || !valid_syllable(&text.to_lowercase())
    {
        return false;
    }
    if text.chars().count() == 1 || EN_GUARDED.contains(&text.to_lowercase().as_str()) {
        let neighbours = [index.checked_sub(1), Some(index + 1)];
        for neighbour in neighbours.into_iter().flatten() {
            if neighbour < words.len()
                && words[neighbour].lang != Lang::Punct
                && foreign(&words[neighbour], spans[neighbour])
            {
                return false;
            }
        }
    }
    true
}

/// Splits normalized Vietnamese text into words and reads each one.
pub(super) fn analyze(normalized: &str, g2p: &dyn Phonemizer) -> Vec<Word> {
    let mut words = Vec::new();
    let mut spans = Vec::new();
    for (token, inside) in marked_tokens(normalized) {
        let word = if is_punct(token) {
            Word {
                text: token.to_owned(),
                phonemes: String::new(),
                lang: Lang::Punct,
            }
        } else {
            let phonemes = g2p.phonemize(token).trim().to_owned();
            Word {
                text: token.to_owned(),
                lang: word_language(token, &phonemes),
                phonemes,
            }
        };
        words.push(word);
        spans.push(inside);
    }
    (0..words.len())
        .map(|index| {
            let promoted = promotable(&words, &spans, index)
                .then(|| vi_reading(&words[index].text.to_lowercase(), g2p))
                .flatten()
                .filter(|reading| !reading.is_empty());
            match promoted {
                Some(phonemes) => Word {
                    text: words[index].text.clone(),
                    phonemes,
                    lang: Lang::Vi,
                },
                None => words[index].clone(),
            }
        })
        .collect()
}
