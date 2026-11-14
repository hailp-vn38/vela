//! Text frontend for Kokoro Vietnamese Lite: text → phoneme chunks → token ids.
//!
//! The model was trained on SEA-G2P dictionary readings rewritten into the Kokoro vocabulary, so
//! this ports the word routing, `adapt` rewrite, and chunking of the model card's reference
//! frontend (`frontend/frontend.ts`). Text normalization (numbers, dates, units) uses the SEA-G2P
//! normalizer already linked into the server instead of the reference TypeScript rules.

use std::{path::Path, sync::LazyLock};

use regex::Regex;
use sea_g2p_rs::{core::dict::PhonemeDict, lang::vi::Normalizer};
use unicode_normalization::UnicodeNormalization;

use crate::providers::tts::{TtsError, kokoro_common::Tokenizer};

/// Phoneme characters per inference. Two boundary tokens are added, and the graph accepts 512.
const CHUNK_PHONEME_BUDGET: usize = 480;
const MAX_TEXT_BYTES: usize = 8_192;

static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[\p{L}\p{M}]+(?:['’-][\p{L}\p{M}]+)*|[^\s\p{L}\p{M}]").expect("valid token regex")
});

/// A run of letters, digits and joiners: a word, a code, or a number with its unit.
static WORDISH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{L}\p{M}\p{N}'’-]+").expect("valid word regex"));

/// Word → reading. The seam between routing rules and the 62 MB dictionary file.
pub(super) trait Lexicon: Send {
    /// A word claimed by both languages has two readings; `prefer_english` picks the side.
    fn lookup(&self, word: &str, prefer_english: bool) -> Option<String>;
}

/// The pinned SEA-G2P dictionary, memory-mapped.
struct SeaLexicon(PhonemeDict);

impl Lexicon for SeaLexicon {
    fn lookup(&self, word: &str, prefer_english: bool) -> Option<String> {
        let key: String = word.to_lowercase().nfc().collect();
        let reading = match self.0.lookup_common(&key) {
            Some((vietnamese, english)) => {
                if prefer_english {
                    english
                } else {
                    vietnamese
                }
            }
            None => self.0.lookup_merged(&key)?,
        };
        (!reading.is_empty()).then(|| reading.to_owned())
    }
}

pub(super) struct Frontend {
    normalizer: Normalizer,
    lexicon: Box<dyn Lexicon>,
    tokenizer: Tokenizer,
}

impl Frontend {
    pub(super) fn open(dictionary: &Path, tokenizer: Tokenizer) -> Result<Self, TtsError> {
        let path = dictionary.to_str().ok_or_else(|| {
            TtsError::IncompatibleContract("Kokoro Lite: non-UTF8 G2P dictionary path".into())
        })?;
        let dictionary = PhonemeDict::new(path).map_err(|error| {
            TtsError::IncompatibleContract(format!("Kokoro Lite G2P dictionary failed: {error}"))
        })?;
        Ok(Self {
            normalizer: Normalizer::new("vi", None),
            lexicon: Box::new(SeaLexicon(dictionary)),
            tokenizer,
        })
    }

    /// Token ids for each inference, in speaking order. Never empty: text with nothing sayable
    /// becomes one short pause so the line keeps its place.
    pub(super) fn token_chunks(&self, text: &str) -> Result<Vec<Vec<i64>>, TtsError> {
        let text = text.trim();
        if text.is_empty() || text.len() > MAX_TEXT_BYTES || text.contains('\0') {
            return Err(TtsError::Failed);
        }
        let normalized = normalize(&self.normalizer, text);
        let chunks: Vec<Vec<i64>> = phoneme_chunks(&normalized, self.lexicon.as_ref())
            .iter()
            .filter_map(|phonemes| self.tokenizer.encode(phonemes).ok())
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
}

/// Expands numbers, dates and units into words, keeping written names as written.
///
/// The SEA-G2P normalizer lowercases and spells capitalised Latin words itself ("ChatGPT" →
/// "chat g p t"), which hides the casing the word router needs. Its `<en>` tag passes text through
/// verbatim, so such words are tagged first and the tags dropped afterwards.
fn normalize(normalizer: &Normalizer, text: &str) -> String {
    let protected = WORDISH.replace_all(text, |found: &regex::Captures<'_>| {
        let word = &found[0];
        // A lone capital is a unit or symbol name (37°C), which the normalizer reads.
        let name = word.len() > 1
            && word.starts_with(|c: char| c.is_ascii_alphabetic())
            && word.ends_with(|c: char| c.is_ascii_alphabetic())
            && word
                .chars()
                .all(|c| c.is_ascii_alphabetic() || c == '-' || c == '\'')
            && word.chars().any(|c| c.is_ascii_uppercase());
        if name {
            format!("<en>{word}</en>")
        } else {
            word.to_owned()
        }
    });
    // No punctuation normalization: it appends a full stop the speaker did not write.
    normalizer
        .normalize(&protected, false)
        .replace("<en>", " ")
        .replace("</en>", " ")
}

/// Splits normalized text into phoneme strings of at most [`CHUNK_PHONEME_BUDGET`] characters.
///
/// Each inference adds its own leading and trailing quiet and resets prosody, so text stays one
/// chunk until the budget forces a split, preferring sentence ends, then clause punctuation.
pub(super) fn phoneme_chunks(normalized: &str, lexicon: &dyn Lexicon) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut words: Vec<&str> = Vec::new();
    let mut raws: Vec<String> = Vec::new();

    for token in TOKEN.find_iter(normalized).map(|found| found.as_str()) {
        let Some(raw) = reading(token, lexicon) else {
            continue;
        };
        let raw_length = raw.chars().count();
        if raw_length > CHUNK_PHONEME_BUDGET {
            continue;
        }
        while !words.is_empty() && joined_length(&raws) + 1 + raw_length > CHUNK_PHONEME_BUDGET {
            let count = split_point(&words);
            flush(&mut chunks, &mut words, &mut raws, count);
        }
        words.push(token);
        raws.push(raw);
    }
    let count = words.len();
    flush(&mut chunks, &mut words, &mut raws, count);
    if chunks.is_empty() {
        chunks.push(".".to_owned());
    }
    chunks
}

fn joined_length(raws: &[String]) -> usize {
    raws.iter().map(|raw| raw.chars().count()).sum::<usize>() + raws.len().saturating_sub(1)
}

fn flush(chunks: &mut Vec<String>, words: &mut Vec<&str>, raws: &mut Vec<String>, count: usize) {
    let phonemes = raws[..count].join(" ");
    words.drain(..count);
    raws.drain(..count);
    // The graph voices a final full stop as a faint syllable after the closing silence
    // ("xin chào ." → "xin chào … ài"). A statement needs no token to end, so it is dropped;
    // "?" and "!" stay because they shape intonation.
    let phonemes = phonemes.trim().trim_end_matches(['.', '…', ' ']);
    if !phonemes.is_empty() {
        chunks.push(phonemes.to_owned());
    }
}

/// Words to emit now: up to the last sentence end, else the last clause mark, else everything.
fn split_point(words: &[&str]) -> usize {
    for boundary in [&['.', '!', '?'][..], &[',', ';', ':'][..]] {
        for index in (1..words.len()).rev() {
            if words[index - 1].ends_with(boundary) {
                return index;
            }
        }
    }
    words.len()
}

/// Phonemes for one token, or `None` when it has no spoken form (a stray symbol, another script).
fn reading(token: &str, lexicon: &dyn Lexicon) -> Option<String> {
    if !token.starts_with(char::is_alphabetic) {
        return matches!(
            token,
            "." | "," | "!" | "?" | ";" | ":" | "—" | "…" | "\"" | "(" | ")" | "“" | "”"
        )
        .then(|| token.to_owned());
    }
    let lower = token.to_lowercase();
    // Six or more capitals is a shouted word (OPENROUTER, NVIDIA), not letters to spell.
    let acronym = is_acronym(token) && token.chars().count() <= 5;
    let known = pronunciation(&lower)
        .map(str::to_owned)
        .or_else(|| lexicon.lookup(token, acronym));
    let english_known = known.as_deref().is_some_and(|k| k.starts_with("<en>"));
    if (acronym && !english_known) || is_spelled(&lower) {
        return Some(spell_lossy(&lower));
    }
    if let Some(known) = known {
        return Some(adapt(&known, token));
    }
    if !acronym && let Some(compound) = compound_reading(token, lexicon) {
        return Some(compound);
    }
    // Out of dictionary: spell what the voice can say and leave the rest out.
    let spelled = spell_lossy(&lower);
    (!spelled.is_empty()).then_some(spelled)
}

fn is_acronym(word: &str) -> bool {
    word.chars().count() >= 2 && word.chars().all(|c| c.is_ascii_uppercase())
}

/// Acronyms said letter by letter although the dictionary has a (wrong) word reading for them.
fn is_spelled(lower: &str) -> bool {
    matches!(lower, "aws" | "ide" | "otp" | "adk" | "adlc")
}

fn spell_lossy(lower: &str) -> String {
    lower
        .chars()
        .filter_map(letter)
        .collect::<Vec<_>>()
        .join(" ")
}

fn spell(word: &str) -> Option<String> {
    word.to_lowercase()
        .chars()
        .map(letter)
        .collect::<Option<Vec<_>>>()
        .map(|letters| letters.join(" "))
}

/// Rewrites a SEA-G2P reading into the Kokoro vocabulary. `source` is the written word: SEA-G2P
/// merges some onsets the model keeps distinct (th, tr, gi, s).
fn adapt(raw: &str, source: &str) -> String {
    let english = raw.starts_with("<en>");
    let mut phones = raw
        .replace("<en>", "")
        .replace("</en>", "")
        .replace("tʃ", "ʧ")
        .replace("dʒ", "ʤ")
        .replace("t\u{32a}", "t")
        .replace('ɗ', "d")
        .replace('ʐ', "ʒ")
        .replace("e-", "æ")
        .replace(['\u{32a}', '\u{329}'], "");
    if english {
        return phones;
    }
    phones = phones
        .chars()
        .map(|c| tone(c).map_or_else(|| c.to_string(), str::to_owned))
        .collect();
    let word = source.to_lowercase();
    if word.starts_with("th") {
        phones.replacen('t', "θ", 1)
    } else if word.starts_with("tr") {
        phones.replacen('ʧ', "ʈʂ", 1)
    } else if word.starts_with("gi") {
        phones.replacen('z', "ʝ", 1)
    } else if word.starts_with('s')
        && !word[1..].starts_with(['c', 'h', 'k', 'l', 'm', 'n', 'p', 't', 'w'])
    {
        phones.replacen('s', "ʂ", 1)
    } else {
        phones
    }
}

/// English reading of a word's parts when the whole word is missing: explicit boundaries
/// (DeepSeek, fine-tuning, GPTModel), else the fewest dictionary words that spell it
/// (openrouter). `None` when it does not split into known parts.
fn compound_reading(word: &str, lexicon: &dyn Lexicon) -> Option<String> {
    let english = |part: &str| -> Option<String> {
        let reading = pronunciation(&part.to_lowercase())
            .map(str::to_owned)
            .or_else(|| lexicon.lookup(part, true))?;
        reading.starts_with("<en>").then(|| adapt(&reading, part))
    };
    // Fewest known English words of three or more letters, by dynamic programming.
    let joined = |part: &str| -> Option<String> {
        let text = part.to_lowercase();
        if !(6..=24).contains(&text.len()) || !text.bytes().all(|b| b.is_ascii_lowercase()) {
            return None;
        }
        let mut best: Vec<Option<Vec<String>>> = vec![None; text.len() + 1];
        best[0] = Some(Vec::new());
        for end in 3..=text.len() {
            for start in 0..=end - 3 {
                let Some(before) = best[start].clone() else {
                    continue;
                };
                if best[end]
                    .as_ref()
                    .is_some_and(|found| found.len() <= before.len() + 1)
                {
                    continue;
                }
                if let Some(reading) = english(&text[start..end]) {
                    let mut readings = before;
                    readings.push(reading);
                    best[end] = Some(readings);
                }
            }
        }
        best[text.len()]
            .take()
            .filter(|found| found.len() > 1)
            .map(|found| found.join(" "))
    };
    // Inside an explicit compound a short part's English reading may lack the <en> tag (to, in).
    let untagged = |part: &str| -> Option<String> {
        if !part.bytes().all(|b| b.is_ascii_alphabetic()) {
            return None;
        }
        let reading = lexicon.lookup(part, true)?;
        Some(if reading.starts_with("<en>") {
            adapt(&reading, part)
        } else {
            adapt(&format!("<en>{reading}"), part)
        })
    };

    let parts = compound_parts(word);
    if parts.len() > 1 {
        return parts
            .iter()
            .map(|part| {
                if is_acronym(part) {
                    spell(part)
                } else {
                    english(part)
                        .or_else(|| joined(part))
                        .or_else(|| untagged(part))
                }
            })
            .collect::<Option<Vec<_>>>()
            .map(|readings| readings.join(" "));
    }
    joined(word)
}

/// Splits at hyphens, lower→upper (`DeepSeek`), and the last capital of a run (`GPTModel`).
fn compound_parts(word: &str) -> Vec<String> {
    let chars: Vec<char> = word.chars().collect();
    let mut parts = vec![String::new()];
    for (index, &current) in chars.iter().enumerate() {
        if current == '-' {
            parts.push(String::new());
            continue;
        }
        if index > 0 {
            let previous = chars[index - 1];
            let camel = previous.is_lowercase() && current.is_uppercase();
            let run_end = previous.is_uppercase()
                && current.is_uppercase()
                && chars.get(index + 1).is_some_and(|next| next.is_lowercase());
            if camel || run_end {
                parts.push(String::new());
            }
        }
        parts.last_mut().expect("at least one part").push(current);
    }
    parts.retain(|part| !part.is_empty());
    parts
}

/// Letter readings for explicit acronyms and out-of-dictionary spelling.
fn letter(character: char) -> Option<&'static str> {
    Some(match character {
        'a' => "eɪ",
        'b' => "biː",
        'c' => "siː",
        'd' => "diː",
        'e' => "iː",
        'f' => "ɛf",
        'g' => "ʤiː",
        'h' => "eɪʧ",
        'i' => "aɪ",
        'j' => "ʤeɪ",
        'k' => "keɪ",
        'l' => "ɛl",
        'm' => "ɛm",
        'n' => "ɛn",
        'o' => "oʊ",
        'p' => "piː",
        'q' => "kjuː",
        'r' => "ɑːɹ",
        's' => "ɛs",
        't' => "tiː",
        'u' => "juː",
        'v' => "viː",
        'w' => "dʌbəljuː",
        'x' => "ɛks",
        'y' => "waɪ",
        'z' => "ziː",
        _ => return None,
    })
}

/// SEA-G2P tone digits → the model's tone marks.
fn tone(character: char) -> Option<&'static str> {
    Some(match character {
        '1' | '7' => "→",
        '2' => "↘",
        '3' | 'ɜ' => "↗",
        '4' => "↓",
        '5' => "ʔ↗",
        '6' => "ʔ↓",
        _ => return None,
    })
}

/// Names the dictionary lacks or cannot split into English words, in its own phone style.
fn pronunciation(lower: &str) -> Option<&'static str> {
    Some(match lower {
        "qwen" => "<en>kwˈɛn",
        "ollama" => "<en>oʊlˈɑːmə",
        "nemotron" => "<en>nˈɛmətɹɑːn",
        "supabase" => "<en>sˈuːpəbeɪs",
        "groq" => "<en>ɡɹˈɑːk",
        "langgraph" => "<en>lˈæŋɡɹæf",
        "langfuse" => "<en>lˈæŋfjuːz",
        "runpod" => "<en>ɹˈʌnpɑːd",
        "dall-e" => "<en>dˈɑːli",
        "chatgpt" => "<en>ʧˈæt ʤˌiːpˌiːtˈiː",
        // All-caps words said as words, not letters.
        "ram" => "<en>ɹˈæm",
        "sim" => "<en>sˈɪm",
        "tech" => "<en>tˈɛk",
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
