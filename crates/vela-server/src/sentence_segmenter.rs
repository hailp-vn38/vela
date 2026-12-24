//! Splits streamed or complete text into short segments for speech synthesis. Shared by Voice
//! speech output and the Inference API speech endpoint.

use crate::config::SpeechOutputConfig;

pub(crate) struct SentenceSegmenter {
    pub(crate) config: SpeechOutputConfig,
    pub(crate) buffer: String,
}
impl SentenceSegmenter {
    pub(crate) fn new(config: SpeechOutputConfig) -> Self {
        Self {
            config,
            buffer: String::new(),
        }
    }
    pub(crate) fn reset(&mut self) {
        self.buffer.clear();
    }
    pub(crate) fn push(&mut self, delta: &str) -> Vec<String> {
        self.buffer.push_str(delta);
        let mut segments = Vec::new();
        while let Some(split) = self.next_split() {
            let segment = self.buffer[..split].trim().to_owned();
            self.buffer.drain(..split);
            if !segment.is_empty() {
                segments.push(segment);
            }
        }
        segments
    }

    fn next_split(&self) -> Option<usize> {
        let max_end = byte_end_at_chars(&self.buffer, self.config.max_chars);
        let search_end = max_end.unwrap_or(self.buffer.len());
        let sentence = self.buffer[..search_end]
            .char_indices()
            .find_map(|(index, ch)| {
                self.is_sentence_boundary(index, ch)
                    .then_some(index + ch.len_utf8())
            });
        if sentence.is_some() {
            return sentence;
        }
        let max_end = max_end?;
        let min_end =
            byte_end_at_chars(&self.buffer, self.config.soft_break_min_chars).unwrap_or(0);
        let mut newline = None;
        let mut punctuation = None;
        let mut whitespace = None;
        for (index, ch) in self.buffer[..max_end].char_indices() {
            let end = index + ch.len_utf8();
            if end < min_end {
                continue;
            }
            match ch {
                '\n' | '\r' => newline = Some(end),
                ',' | ';' | ':' => punctuation = Some(end),
                ch if ch.is_whitespace() => whitespace = Some(end),
                _ => {}
            }
        }
        newline.or(punctuation).or(whitespace).or(Some(max_end))
    }

    fn is_sentence_boundary(&self, index: usize, ch: char) -> bool {
        let next = self.buffer[index + ch.len_utf8()..].chars().next();
        let sentence_dot = ch == '.'
            && match next {
                Some(next) => {
                    next.is_whitespace() || matches!(next, '"' | '\'' | ')' | ']' | '”' | '’')
                }
                // Undecided until the next character: "TP.HCM", "v.v.", "3.5". `finish` takes
                // a dot that ends the text.
                None => false,
            };
        sentence_dot || matches!(ch, '!' | '?' | '\u{3002}' | '\u{ff01}' | '\u{ff1f}')
    }
    pub(crate) fn finish(&mut self) -> Option<String> {
        let text = self.buffer.trim().to_owned();
        self.buffer.clear();
        (!text.is_empty()).then_some(text)
    }
}

fn byte_end_at_chars(text: &str, limit: usize) -> Option<usize> {
    if limit == 0 {
        return Some(0);
    }
    text.char_indices()
        .nth(limit - 1)
        .map(|(index, ch)| index + ch.len_utf8())
}
