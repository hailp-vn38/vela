use unicode_normalization::UnicodeNormalization;

#[derive(Default)]
pub(super) struct JsonFilter {
    pub(super) candidate: String,
    depth: usize,
    in_string: bool,
    escaped: bool,
    last_emitted: Option<char>,
    skip_next_space: bool,
}
impl JsonFilter {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }
    pub(super) fn push(&mut self, delta: &str) -> String {
        let mut output = String::new();
        for ch in delta.chars() {
            if self.depth == 0 {
                if matches!(ch, '{' | '[') {
                    self.depth = 1;
                    self.candidate.push(ch);
                } else {
                    if self.skip_next_space && ch == ' ' {
                        self.skip_next_space = false;
                        continue;
                    }
                    self.skip_next_space = false;
                    output.push(ch);
                    self.last_emitted = Some(ch);
                }
                continue;
            }
            self.candidate.push(ch);
            if self.escaped {
                self.escaped = false;
            } else if ch == '\\' && self.in_string {
                self.escaped = true;
            } else if ch == '"' {
                self.in_string = !self.in_string;
            } else if !self.in_string {
                match ch {
                    '{' | '[' => self.depth += 1,
                    '}' | ']' => self.depth -= 1,
                    _ => {}
                }
            }
            if self.depth == 0 {
                if serde_json::from_str::<serde_json::Value>(&self.candidate).is_ok() {
                    if self.last_emitted.is_some_and(char::is_alphanumeric) {
                        output.push(' ');
                        self.last_emitted = Some(' ');
                    }
                    self.skip_next_space = self.last_emitted == Some(' ');
                } else {
                    output.push_str(&self.candidate);
                    self.last_emitted = Some(ch);
                    self.skip_next_space = false;
                }
                self.candidate.clear();
            }
        }
        output
    }
    pub(super) fn finish(&mut self) -> String {
        self.depth = 0;
        self.in_string = false;
        self.escaped = false;
        std::mem::take(&mut self.candidate)
    }
}

pub(super) fn sanitize_tts_text(input: &str) -> String {
    let normalized = input.nfc().collect::<String>();
    let mut output = String::with_capacity(normalized.len());
    let mut pending_space = false;
    for ch in normalized.chars() {
        let ch = match ch {
            ':' | ';' => ',',
            '!' | '?' | '-' => '.',
            _ => ch,
        };
        if ch.is_alphanumeric() || matches!(ch, '.' | ',') {
            if pending_space && !output.is_empty() {
                output.push(' ');
            }
            pending_space = false;
            output.push(ch);
        } else {
            pending_space = true;
        }
    }
    if output.chars().any(char::is_alphanumeric) {
        output.trim().to_owned()
    } else {
        String::new()
    }
}
