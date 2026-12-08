//! In-process Vietnamese G2P for the ContextBox Kokoro model.
//!
//! Ports `vig2p` 0.1.2: each word goes through SEA-G2P (normalize, then phonemize) on its own,
//! and the result is rewritten into the phoneme alphabet the ContextBox tokenizer expects.

use std::{path::Path, sync::LazyLock};

use regex::Regex;
use sea_g2p_rs::{g2p::G2PEngine, lang::vi::Normalizer};

use crate::providers::tts::TtsError;

const FIXUPS: &[(&str, &str)] = &[
    ("t\u{283}", "\u{2a7}"),
    ("t\u{32a}", "\u{e100}"),
    ("\u{e100}", "t"),
    ("e-", "æ"),
    ("1", "→"),
    ("7", "→"),
    ("2", "↘"),
    ("ɜ", "↗"),
    ("3", "↗"),
    ("4", "↓"),
    ("5", "ʔ↗"),
    ("6", "ʔ↓"),
    ("ɗ", "d"),
    ("ʐ", "ʒ"),
    ("\u{32a}", ""),
    ("-", ""),
    ("\u{2013}", "\u{2014}"),
    ("*", ""),
    ("/", " "),
    ("&", " "),
    ("'", ""),
    ("\u{2019}", ""),
    ("\u{2018}", ""),
    ("đ", "d"),
    ("\u{329}", ""),
];

/// A word, a whitespace run, or any other single character.
static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[A-Za-zÀ-ỹĐđ]+(?:[-'][A-Za-zÀ-ỹĐđ]+)*|\s+|.").expect("valid token regex")
});
static G_I_ONSET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^g[iìíỉĩị]").expect("valid onset regex"));
const NON_VI_S_CLUSTERS: &[&str] = &["sc", "sh", "sk", "sl", "sm", "sn", "sp", "st", "sw"];

pub(super) struct VietnameseG2p {
    normalizer: Normalizer,
    engine: G2PEngine,
}

impl VietnameseG2p {
    pub(super) fn load(dictionary: &Path) -> Result<Self, TtsError> {
        let path = dictionary.to_str().ok_or_else(|| {
            TtsError::IncompatibleContract("Kokoro VI: non-UTF8 G2P dictionary path".into())
        })?;
        let engine = G2PEngine::new(path).map_err(|error| {
            TtsError::IncompatibleContract(format!("Kokoro VI G2P dictionary failed: {error}"))
        })?;
        Ok(Self {
            normalizer: Normalizer::new("vi", None),
            engine,
        })
    }

    pub(super) fn phonemes(&self, text: &str) -> Result<String, TtsError> {
        let text = text.replace(['’', '‘'], "'");
        let mut out = String::new();
        for token in TOKEN.find_iter(&text).map(|m| m.as_str()) {
            if token.chars().all(char::is_whitespace) {
                out.push(' ');
            } else if token.starts_with(is_word_char) {
                out.push_str(&fix_word(&self.word(token), token));
            } else {
                out.push_str(&fix(token));
            }
        }
        let phonemes = out.trim();
        if phonemes.is_empty() {
            return Err(TtsError::Failed);
        }
        Ok(phonemes.to_owned())
    }

    fn word(&self, word: &str) -> String {
        self.engine
            .phonemize(&self.normalizer.normalize(word, false))
    }
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphabetic() || ('À'..='ỹ').contains(&c) || c == 'Đ' || c == 'đ'
}

fn fix(phonemes: &str) -> String {
    FIXUPS
        .iter()
        .fold(phonemes.to_owned(), |text, (old, new)| text.replace(old, new))
}

/// Restores the Vietnamese onsets that the generic mapping flattens.
fn fix_word(phonemes: &str, word: &str) -> String {
    let phonemes = fix(phonemes);
    let word = word.to_lowercase();
    if word.starts_with("th") {
        phonemes.replacen('t', "θ", 1)
    } else if word.starts_with("tr") {
        phonemes.replacen('ʧ', "ʈʂ", 1)
    } else if word.starts_with('s') && !NON_VI_S_CLUSTERS.iter().any(|c| word.starts_with(c)) {
        phonemes.replacen('s', "ʂ", 1)
    } else if G_I_ONSET.is_match(&word) {
        phonemes.replacen('z', "ʝ", 1)
    } else {
        phonemes
    }
}

#[cfg(test)]
#[path = "g2p_tests.rs"]
mod tests;
