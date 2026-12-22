//! Text to the sentences synthesized one by one. Unlike Voice, nothing the client wrote is removed
//! from a sentence; only pieces with nothing to read are dropped.

use crate::{config::SpeechOutputConfig, sentence_segmenter::SentenceSegmenter};
use unicode_normalization::UnicodeNormalization;

pub(super) fn segments(input: &str) -> Vec<String> {
    let text: String = input.nfc().collect();
    let mut segmenter = SentenceSegmenter::new(SpeechOutputConfig::default());
    let mut segments = segmenter.push(&text);
    segments.extend(segmenter.finish());
    segments.retain(|segment| segment.chars().any(char::is_alphanumeric));
    segments
}

#[cfg(test)]
mod tests {
    use super::segments;

    #[test]
    fn splits_sentences_and_keeps_symbols() {
        assert_eq!(
            segments("Giảm 50% hôm nay. Mở cửa 8/12! ... "),
            ["Giảm 50% hôm nay.", "Mở cửa 8/12!"]
        );
    }

    #[test]
    fn long_text_without_punctuation_is_cut_to_160_characters() {
        let text = "xin chào ".repeat(100);
        let segments = segments(&text);
        assert!(segments.len() > 1);
        assert!(segments.iter().all(|s| s.chars().count() <= 160));
        assert_eq!(segments.join(" "), text.trim());
    }
}
