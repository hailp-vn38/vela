//! Phones → Kokoro token ids: port of the reference `may_kokoro/tokens.py` (`KokoroMap`).
//!
//! The model keeps Kokoro's 178-row embedding. A frontend symbol Kokoro knows maps to its row
//! (directly or through a misaki alias); a new sound took one of Kokoro's free rows, in symbol
//! table order. Vietnamese tones are eight more free rows, placed after a syllable's last vowel.

use std::{collections::HashMap, fs, path::Path};

use serde::Deserialize;
use unicode_normalization::UnicodeNormalization;

use super::{
    ipa::{Phone, VOWEL_CHARS},
    words::Lang,
};
use crate::providers::tts::TtsError;

const N_TOKEN: i64 = 178;
const SPECIAL_ZERO: &[&str] = &["<pad>", "<bos>", "<eos>"];
const ALIAS: &[(&str, &str)] = &[
    ("tʃ", "ʧ"),
    ("dʒ", "ʤ"),
    ("ts", "ʦ"),
    ("tɕ", "ʨ"),
    ("dʑ", "ʥ"),
    ("ʈʂ", "ꭧ"),
    ("aɪ", "I"),
    ("eɪ", "A"),
    ("oʊ", "O"),
    ("aʊ", "W"),
    ("ɔɪ", "Y"),
    ("əʊ", "Q"),
    ("ɹ̩", "ɨ"),
    ("ɻ̩", "ɨ"),
    ("cl", "ʔ"),
    ("-", "—"),
    ("'", "\""),
];
/// Symbols that took a new row. Only membership matters at inference; `ɗ` was pinned to row 79.
const NEW_ROWS: &[&str] = &[
    "t̪", "əː", "e-", "yə", "iɛ", "uə", "ə1", "e1", "iɛ1", "aː", "ɗ", "n̩", "ɑ̃", "ḁ", "e̥", "i̥", "o̥",
    "ɯ̥", "iː", "uː", "ɑː", "ɔː", "ɜː", "ɪə", "tsʰ", "tɕʰ", "ʈʂʰ", "kʰ", "pʰ", "tʰ", "bʲ", "dʲ",
    "kʲ", "mʲ", "pʲ", "tʲ", "ɡʲ", "ɾʲ", "kʷ", "ɡʷ", "ʐ",
];
const FIXED_ROWS: &[(&str, i64)] = &[("ɗ", 79)];
const VI_TONES: usize = 8;

#[derive(Deserialize)]
struct SymbolFile {
    symbols: Vec<String>,
}

#[derive(Deserialize)]
struct KokoroConfig {
    vocab: HashMap<String, i64>,
}

fn nfc(text: &str) -> String {
    text.nfc().collect()
}

pub(super) struct KokoroMap {
    rows: HashMap<String, i64>,
    /// Row of tone 1..=8, at index tone - 1.
    vi_tones: [i64; VI_TONES],
    primary_stress: i64,
    secondary_stress: i64,
    pub(super) space: i64,
}

fn invalid(reason: impl Into<String>) -> TtsError {
    TtsError::IncompatibleContract(format!("Bambu symbol mapping: {}", reason.into()))
}

impl KokoroMap {
    pub(super) fn load(symbols: &Path, kokoro_config: &Path) -> Result<Self, TtsError> {
        let symbols: SymbolFile =
            serde_json::from_slice(&fs::read(symbols).map_err(|_| invalid("unreadable symbols"))?)
                .map_err(|_| invalid("invalid symbols"))?;
        let config: KokoroConfig = serde_json::from_slice(
            &fs::read(kokoro_config).map_err(|_| invalid("unreadable vocabulary"))?,
        )
        .map_err(|_| invalid("invalid vocabulary"))?;
        Self::build(&symbols.symbols, &config.vocab)
    }

    pub(super) fn build(
        symbols: &[String],
        vocab: &HashMap<String, i64>,
    ) -> Result<Self, TtsError> {
        let mut free: Vec<i64> = (1..N_TOKEN)
            .filter(|row| !vocab.values().any(|used| used == row))
            .collect();
        let mut take = |fixed: Option<i64>| -> Result<i64, TtsError> {
            let row = fixed
                .or_else(|| free.first().copied())
                .ok_or_else(|| invalid("no free row"))?;
            let position = free
                .iter()
                .position(|free| *free == row)
                .ok_or_else(|| invalid(format!("row {row} is not free")))?;
            free.remove(position);
            Ok(row)
        };
        let known = |symbol: &str| {
            vocab
                .get(symbol)
                .copied()
                .ok_or_else(|| invalid(format!("{symbol:?} is not in the vocabulary")))
        };
        let mut rows = HashMap::new();
        for symbol in symbols.iter().map(|symbol| nfc(symbol)) {
            let row = if SPECIAL_ZERO.contains(&symbol.as_str()) {
                0
            } else if symbol == "<unk>" {
                continue;
            } else if let Some(row) = vocab.get(&symbol) {
                *row
            } else if let Some((_, target)) = ALIAS.iter().find(|(alias, _)| nfc(alias) == symbol) {
                known(target)?
            } else if NEW_ROWS.iter().any(|new| nfc(new) == symbol) {
                let fixed = FIXED_ROWS
                    .iter()
                    .find(|(name, _)| nfc(name) == symbol)
                    .map(|(_, row)| *row);
                take(fixed)?
            } else {
                return Err(invalid(format!("{symbol:?} has no Kokoro row")));
            };
            rows.insert(symbol, row);
        }
        let mut vi_tones = [0; VI_TONES];
        for row in &mut vi_tones {
            *row = take(None)?;
        }
        Ok(Self {
            space: *rows.get(" ").ok_or_else(|| invalid("no space symbol"))?,
            rows,
            vi_tones,
            primary_stress: known("ˈ")?,
            secondary_stress: known("ˌ")?,
        })
    }

    pub(super) fn knows(&self, symbol: &str) -> bool {
        self.rows.contains_key(&nfc(symbol))
    }

    /// Kokoro ids of `phones`, without boundary zeros. Phones of unknown symbols are skipped.
    pub(super) fn convert(&self, phones: &[Phone]) -> Vec<i64> {
        let vowel = |phone: &Phone| {
            let decomposed: String = phone.symbol.nfd().collect();
            decomposed
                .chars()
                .next()
                .is_some_and(|c| VOWEL_CHARS.contains(c))
                || decomposed.contains('\u{329}')
        };
        // A Vietnamese word group is one syllable: its tone goes after its last vowel.
        let mut tone_after: HashMap<usize, i64> = HashMap::new();
        let mut start = 0;
        while start < phones.len() {
            let mut end = start;
            while end + 1 < phones.len()
                && phones[end + 1].word == phones[start].word
                && phones[end + 1].lang == phones[start].lang
            {
                end += 1;
            }
            if phones[start].lang == Lang::Vi
                && let Some(last) = (start..=end).rev().find(|&index| vowel(&phones[index]))
                && let Some(row) = usize::from(phones[last].tone)
                    .checked_sub(1)
                    .and_then(|index| self.vi_tones.get(index))
            {
                tone_after.insert(last, *row);
            }
            start = end + 1;
        }
        let mut ids = Vec::with_capacity(phones.len() * 2);
        for (index, phone) in phones.iter().enumerate() {
            let Some(row) = self.rows.get(&nfc(&phone.symbol)) else {
                continue;
            };
            if phone.lang == Lang::En && vowel(phone) {
                match phone.stress {
                    1 => ids.push(self.primary_stress),
                    2 => ids.push(self.secondary_stress),
                    _ => {}
                }
            }
            ids.push(*row);
            if let Some(tone) = tone_after.get(&index) {
                ids.push(*tone);
            }
        }
        ids
    }
}
