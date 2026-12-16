//! Text frontend for Bambu Breeze: text → sentence chunks → Kokoro token ids.
//!
//! The model reads the ids of its reference frontend (`mirent_voice` v3 + `may_kokoro/tokens.py`),
//! so this ports it: Vietnamese pre-rules, SEA-G2P normalization and readings, the v2 language
//! decision, the IPA tokenizer with tone and stress, and the Kokoro row mapping.

mod ipa;
mod kokoro_map;
mod rules;
mod sentences;
mod syllable;
mod words;

use std::{collections::HashSet, path::Path, sync::LazyLock};

use fancy_regex::Regex;
use sea_g2p_rs::{g2p::G2PEngine, lang::vi::Normalizer};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::providers::tts::TtsError;

use kokoro_map::KokoroMap;
use words::Phonemizer;

/// Ids per inference, boundary zeros included: PL-BERT reads 512 positions at most.
const MAX_IDS: usize = 512;
const MAX_TEXT_BYTES: usize = 8_192;

/// Loanwords SEA-G2P would read with its English engine, respelled as Vietnamese readers say them.
const OVERRIDES: &[(&str, &str)] = &[
    ("phan-xi-păng", "Phan Xi Păng"),
    ("phanxipan", "Phan Xi Păng"),
    ("fansipan", "Phan Xi Păng"),
    ("fanxipan", "Phan Xi Păng"),
];

static OVERRIDE: LazyLock<Regex> = LazyLock::new(|| {
    let names = OVERRIDES
        .iter()
        .map(|(name, _)| regex::escape(name))
        .collect::<Vec<_>>()
        .join("|");
    Regex::new(&format!(r"(?i)(?<![\w])({names})(?![\w])")).expect("valid override regex")
});

struct SeaG2p(G2PEngine);

impl Phonemizer for SeaG2p {
    fn phonemize(&self, text: &str) -> String {
        self.0.phonemize(text)
    }
}

pub(super) struct Frontend {
    normalizer: Normalizer,
    g2p: Box<dyn Phonemizer>,
    map: KokoroMap,
}

impl Frontend {
    pub(super) fn open(
        dictionary: &Path,
        symbols: &Path,
        kokoro_config: &Path,
    ) -> Result<Self, TtsError> {
        let path = dictionary.to_str().ok_or_else(|| {
            TtsError::IncompatibleContract("Bambu: non-UTF8 G2P dictionary path".into())
        })?;
        let engine = G2PEngine::new(path).map_err(|error| {
            TtsError::IncompatibleContract(format!("Bambu G2P dictionary failed: {error}"))
        })?;
        Ok(Self {
            normalizer: Normalizer::new("vi", None),
            g2p: Box::new(SeaG2p(engine)),
            map: KokoroMap::load(symbols, kokoro_config)?,
        })
    }

    /// Token ids for each inference, in speaking order, each with its boundary zeros.
    pub(super) fn token_chunks(&self, text: &str) -> Result<Vec<Vec<i64>>, TtsError> {
        let text = text.trim();
        if text.is_empty() || text.len() > MAX_TEXT_BYTES || text.contains('\0') {
            return Err(TtsError::Failed);
        }
        let chunks: Vec<Vec<i64>> = sentences::split_sentences(text)
            .iter()
            .flat_map(|sentence| bounded(self.ids(sentence), self.map.space))
            .map(|ids| {
                let mut tokens = Vec::with_capacity(ids.len() + 2);
                tokens.push(0);
                tokens.extend(ids);
                tokens.push(0);
                tokens
            })
            .collect();
        if chunks.is_empty() {
            return Err(TtsError::Failed);
        }
        Ok(chunks)
    }

    /// Kokoro ids of one sentence. A word with letters the model has no symbol for is read
    /// without its foreign diacritics; symbols still unknown are skipped.
    fn ids(&self, sentence: &str) -> Vec<i64> {
        let mut phones = self.phones(sentence);
        if phones.iter().any(|phone| !self.map.knows(&phone.symbol)) {
            phones = self.phones(&fold_foreign(sentence));
        }
        self.map.convert(&phones)
    }

    fn phones(&self, sentence: &str) -> Vec<ipa::Phone> {
        let normalized = self.normalize(sentence);
        ipa::encode(&words::analyze(&normalized, self.g2p.as_ref()))
    }

    fn normalize(&self, sentence: &str) -> String {
        let ruled = rules::pre_rules_vi(sentence);
        let respelled = OVERRIDE
            .try_replacen(&ruled, 0, |captures: &fancy_regex::Captures<'_>| {
                let written = &captures[1];
                let lower = written.to_lowercase();
                let reading = OVERRIDES
                    .iter()
                    .find(|(name, _)| *name == lower)
                    .map_or(written, |(_, reading)| *reading);
                if written.starts_with(char::is_uppercase) {
                    reading.to_owned()
                } else {
                    reading.to_lowercase()
                }
            })
            .map_or_else(|_| ruled.clone(), |output| output.into_owned());
        self.normalizer.normalize(&respelled, false)
    }
}

/// Splits ids that would overflow one inference at the last word space before the limit.
fn bounded(mut ids: Vec<i64>, space: i64) -> Vec<Vec<i64>> {
    let limit = MAX_IDS - 2;
    let mut chunks = Vec::new();
    while ids.len() > limit {
        let cut = ids[..limit]
            .iter()
            .rposition(|id| *id == space)
            .filter(|cut| *cut > 0)
            .unwrap_or(limit);
        let rest = ids.split_off(cut);
        chunks.push(ids);
        ids = rest.into_iter().skip_while(|id| *id == space).collect();
    }
    if !ids.is_empty() {
        chunks.push(ids);
    }
    chunks
}

static VI_LETTERS: LazyLock<HashSet<char>> = LazyLock::new(|| {
    let tones = ["", "\u{300}", "\u{301}", "\u{303}", "\u{309}", "\u{323}"];
    let mut letters: HashSet<char> = "aăâeêioôơuưy"
        .chars()
        .flat_map(|vowel| {
            tones
                .iter()
                .filter_map(move |tone| format!("{vowel}{tone}").nfc().next())
        })
        .collect();
    letters.insert('đ');
    letters
});

static WORD_RUN: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"\w+").expect("valid word regex"));

/// A word with a letter outside the Vietnamese alphabet is foreign: the whole word loses its
/// diacritics (Chişinău → Chisinau, Søren → Soren). Vietnamese words stay as they are.
pub(super) fn fold_foreign(text: &str) -> String {
    let text: String = text.nfc().collect();
    WORD_RUN
        .replace_all(&text, |captures: &regex::Captures<'_>| {
            let word = &captures[0];
            let vietnamese = word.chars().all(|c| {
                c.is_ascii()
                    || !c.is_alphabetic()
                    || c.to_lowercase().all(|lower| VI_LETTERS.contains(&lower))
            });
            if vietnamese {
                return word.to_owned();
            }
            let folded: String = word
                .chars()
                .map(|c| match c {
                    'ø' => "o".to_owned(),
                    'Ø' => "O".to_owned(),
                    'æ' => "ae".to_owned(),
                    'Æ' => "AE".to_owned(),
                    'ß' => "ss".to_owned(),
                    'ł' => "l".to_owned(),
                    'Ł' => "L".to_owned(),
                    'œ' => "oe".to_owned(),
                    'Œ' => "OE".to_owned(),
                    'đ' => "d".to_owned(),
                    'Đ' => "D".to_owned(),
                    other => other.to_string(),
                })
                .collect();
            folded.nfkd().filter(|c| !is_combining_mark(*c)).collect()
        })
        .into_owned()
}

#[cfg(test)]
mod tests;
