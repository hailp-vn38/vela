/// How much a single read may return, scaled to the model's context window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadBudget {
    pub default_lines: usize,
    pub max_window_chars: usize,
    pub compact_index_max_chars: usize,
}

impl ReadBudget {
    pub fn for_context_limit(context_limit_tokens: usize) -> Self {
        let (default_lines, max_window_chars, compact_index_max_chars) = match context_limit_tokens
        {
            0..=16_000 => (110, 5_200, 3_200),
            16_001..=64_000 => (220, 16_000, 6_000),
            _ => (400, 36_000, 12_000),
        };
        Self {
            default_lines,
            max_window_chars,
            compact_index_max_chars,
        }
    }
}

impl Default for ReadBudget {
    fn default() -> Self {
        Self::for_context_limit(200_000)
    }
}
