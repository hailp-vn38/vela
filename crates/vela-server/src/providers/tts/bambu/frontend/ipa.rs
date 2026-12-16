//! Words → phones with tone and stress: port of the reference `tokenizer.py` (`IpaTokenizer`).
//!
//! SEA-G2P writes Vietnamese tones as digits after the nucleus, except sắc, which it writes as
//! "ɜ". Tone is an attribute of every phone of its syllable here; the Kokoro mapping later turns
//! it into one tone token after the syllable's last vowel.

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use super::words::{Lang, Word};

pub(super) const SPACE: &str = " ";
const SAC: u8 = 3;
/// Multi-character units, matched before single characters (all two code points).
const MULTI: &[&str] = &[
    "tʃ", "dʒ", "t̪", "e-", "iɛ", "uə", "yə", "ɨə", "eɪ", "aɪ", "aʊ", "oʊ", "ɔɪ", "əʊ", "eə", "ɪə",
    "ʊə",
];
const STOP_CODAS: &[&str] = &["p", "t", "t̪", "c", "k"];
pub(super) const VOWEL_CHARS: &str = "aeiouyɑɐɒæɛɜəɚɪʊʌɔɨɯøœɤᵻ";

/// One phone of the utterance, before it is mapped to a Kokoro row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Phone {
    pub(super) symbol: String,
    /// 0 none, 1 ngang … 6 nặng, 7 sắc and 8 nặng on a checked syllable.
    pub(super) tone: u8,
    /// 0 none, 1 primary, 2 secondary.
    pub(super) stress: u8,
    pub(super) lang: Lang,
    /// Index of the word the phone belongs to.
    pub(super) word: usize,
}

fn tone_digit(unit: &str) -> Option<u8> {
    match unit {
        "2" => Some(2),
        "4" => Some(4),
        "5" => Some(5),
        "6" => Some(6),
        _ => None,
    }
}

fn is_vowel(unit: &str) -> bool {
    unit.chars().next().is_some_and(|c| VOWEL_CHARS.contains(c))
}

/// Splits one phonemized syllable into units; stress marks and tone digits are units of their
/// own, length marks, combining marks and SEA-G2P's short-vowel "1" stay on their unit.
pub(super) fn split_units(syllable: &str) -> Vec<String> {
    let chars: Vec<char> = syllable.nfc().collect();
    let mut units = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        if matches!(c, 'ˈ' | 'ˌ' | '2' | '4' | '5' | '6') {
            units.push(c.to_string());
            index += 1;
            continue;
        }
        let multi = MULTI.iter().find(|multi| {
            let multi: Vec<char> = multi.chars().collect();
            chars[index..].starts_with(&multi)
        });
        let mut unit = match multi {
            Some(multi) => {
                index += multi.chars().count();
                (*multi).to_owned()
            }
            None => {
                index += 1;
                c.to_string()
            }
        };
        while index < chars.len()
            && (is_combining_mark(chars[index]) || matches!(chars[index], 'ː' | '1'))
        {
            unit.push(chars[index]);
            index += 1;
        }
        units.push(unit);
    }
    units
}

fn push(phones: &mut Vec<Phone>, symbol: &str, tone: u8, stress: u8, lang: Lang, word: usize) {
    phones.push(Phone {
        symbol: symbol.to_owned(),
        tone,
        stress,
        lang,
        word,
    });
}

fn syllable(phones: &mut Vec<Phone>, syllable: &str, lang: Lang, word: usize) {
    let vietnamese = lang == Lang::Vi;
    let mut symbols: Vec<String> = Vec::new();
    let mut stresses: Vec<u8> = Vec::new();
    let mut tone = 0;
    let mut pending_stress = 0;
    for unit in split_units(syllable) {
        if unit == "ˈ" {
            pending_stress = 1;
        } else if unit == "ˌ" {
            pending_stress = 2;
        } else if let Some(digit) = tone_digit(&unit) {
            if vietnamese {
                tone = digit;
            }
        } else if unit == "ɜ" && vietnamese {
            tone = SAC;
        } else {
            let mut stress = 0;
            if pending_stress != 0 && is_vowel(&unit) {
                stress = std::mem::take(&mut pending_stress);
            }
            symbols.push(unit);
            stresses.push(stress);
        }
    }
    if vietnamese {
        if tone == 0 {
            tone = 1;
        }
        if symbols
            .last()
            .is_some_and(|last| STOP_CODAS.contains(&last.as_str()))
        {
            tone = match tone {
                SAC => 7,
                6 => 8,
                other => other,
            };
        }
        // A Vietnamese syllable carries its word stress on every phone.
        let word_stress = stresses.iter().copied().max().unwrap_or(0);
        stresses.iter_mut().for_each(|stress| *stress = word_stress);
    }
    for (symbol, stress) in symbols.iter().zip(stresses) {
        push(
            phones,
            symbol,
            if vietnamese { tone } else { 0 },
            stress,
            lang,
            word,
        );
    }
}

fn pop_space(phones: &mut Vec<Phone>) -> bool {
    if phones.last().is_some_and(|phone| phone.symbol == SPACE) {
        phones.pop();
        return true;
    }
    false
}

/// The phones of `words`: syllables, then a space after each word; punctuation replaces the
/// space before it.
pub(super) fn encode(words: &[Word]) -> Vec<Phone> {
    let mut phones = Vec::new();
    for (index, word) in words.iter().enumerate() {
        if word.lang == Lang::Punct {
            pop_space(&mut phones);
            let symbol = match word.text.as_str() {
                "–" => "—",
                "“" | "”" => "\"",
                "‘" | "’" => "'",
                other => other,
            };
            push(&mut phones, symbol, 0, 0, Lang::Punct, index);
        } else {
            for part in word.phonemes.split_whitespace() {
                syllable(&mut phones, part, word.lang, index);
            }
        }
        push(&mut phones, SPACE, 0, 0, Lang::Punct, index);
    }
    while pop_space(&mut phones) {}
    phones
}
