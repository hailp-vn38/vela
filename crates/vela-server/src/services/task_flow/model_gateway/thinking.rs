const THINK_OPEN: &str = "<think>";
const THINK_CLOSE: &str = "</think>";

/// Bộ lọc `<think>...</think>` theo từng mảnh stream để không phát suy nghĩ nháp ra `TextDelta`.
pub(super) struct ThinkStreamFilter {
    buf: String,
    in_think: bool,
    emitted_any: bool,
    trim_after_think: bool,
}

impl ThinkStreamFilter {
    pub(super) fn new() -> Self {
        Self {
            buf: String::new(),
            in_think: false,
            emitted_any: false,
            trim_after_think: false,
        }
    }

    pub(super) fn push(&mut self, chunk: &str) -> String {
        self.buf.push_str(chunk);
        let mut out = String::new();
        loop {
            if self.in_think {
                if let Some(idx) = self.buf.find(THINK_CLOSE) {
                    self.buf.drain(..idx + THINK_CLOSE.len());
                    self.in_think = false;
                    self.trim_after_think = true;
                    continue;
                }
                let keep = partial_tag_suffix(&self.buf, THINK_CLOSE);
                let drop_len = self.buf.len() - keep;
                if drop_len > 0 {
                    self.buf.drain(..drop_len);
                }
                break;
            }

            if self.trim_after_think {
                let trimmed = if !self.emitted_any {
                    self.buf.trim_start()
                } else {
                    self.buf.trim_start_matches(['\r', '\n'])
                };
                let trimmed_len = self.buf.len() - trimmed.len();
                if trimmed_len > 0 {
                    self.buf.drain(..trimmed_len);
                }
                if self.buf.is_empty() {
                    break;
                }
                self.trim_after_think = false;
            }

            if let Some(idx) = self.buf.find(THINK_OPEN) {
                let prefix = &self.buf[..idx];
                if !prefix.is_empty()
                    && !(out.is_empty() && !self.emitted_any && prefix.trim().is_empty())
                {
                    out.push_str(prefix);
                    self.emitted_any = true;
                }
                self.buf.drain(..idx + THINK_OPEN.len());
                self.in_think = true;
                continue;
            }

            let hold = partial_tag_suffix(&self.buf, THINK_OPEN);
            let safe_len = self.buf.len() - hold;
            if safe_len == 0 {
                break;
            }
            out.push_str(&self.buf[..safe_len]);
            self.emitted_any = true;
            self.buf.drain(..safe_len);
            break;
        }
        out
    }

    pub(super) fn flush(&mut self) -> String {
        if self.in_think || self.buf.is_empty() {
            self.buf.clear();
            return String::new();
        }
        let tail = std::mem::take(&mut self.buf);
        if self.trim_after_think {
            self.trim_after_think = false;
            if !self.emitted_any {
                return tail.trim_start().to_owned();
            }
            return tail.trim_start_matches(['\r', '\n']).to_owned();
        }
        tail
    }
}

/// Độ dài hậu tố dài nhất của `text` trùng với tiền tố của `tag` (nhỏ hơn `tag.len()`).
fn partial_tag_suffix(text: &str, tag: &str) -> usize {
    let max_len = (tag.len() - 1).min(text.len());
    for len in (1..=max_len).rev() {
        let start = text.len() - len;
        if text.is_char_boundary(start) && tag.starts_with(&text[start..]) {
            return len;
        }
    }
    0
}
