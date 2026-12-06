//! Parser for `---FILE: wiki/path.md--- ... ---END FILE---` blocks in LLM output
//! (the part of `llm-wiki-rs` `prompts/ingest.rs` that `apply_ingest_file_blocks` needs).

use crate::vault::DocPath;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileBlock {
    /// Normalised vault path under `wiki/`.
    pub path: String,
    pub content: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ParsedBlocks {
    pub blocks: Vec<FileBlock>,
    pub warnings: Vec<String>,
    /// Paths whose block never closed (the output was cut off).
    pub truncated_paths: Vec<String>,
}

fn is_safe_wiki_path(path: &str) -> bool {
    path.starts_with("wiki/") && DocPath::parse(path).is_ok()
}

fn opener_path(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.len() <= 6 || !trimmed.starts_with("---") || !trimmed.ends_with("---") {
        return None;
    }
    let inner = trimmed[3..trimmed.len() - 3].trim();
    let rest = ["FILE:", "file:", "File:"]
        .iter()
        .find_map(|prefix| inner.strip_prefix(prefix))?;
    Some(rest.trim().to_string())
}

fn is_closer(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.len() <= 6 || !trimmed.starts_with("---") || !trimmed.ends_with("---") {
        return false;
    }
    let words: Vec<&str> = trimmed[3..trimmed.len() - 3].split_whitespace().collect();
    words.len() == 2
        && words[0].eq_ignore_ascii_case("END")
        && words[1].eq_ignore_ascii_case("FILE")
}

/// A code fence marker (`` ``` `` or `~~~`) with its character and length.
fn fence(line: &str) -> Option<(char, usize)> {
    let indent = line.chars().take_while(|&c| c == ' ').count();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let first = rest.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let run = rest.chars().take_while(|&c| c == first).count();
    (run >= 3).then_some((first, run))
}

/// Parse the blocks of `text`. A literal `---END FILE---` inside a code fence does not close a block.
pub(crate) fn parse_file_blocks(text: &str) -> ParsedBlocks {
    let normalized = text.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut out = ParsedBlocks::default();
    let mut i = 0;
    while i < lines.len() {
        let Some(raw_path) = opener_path(lines[i]) else {
            i += 1;
            continue;
        };
        let path = raw_path.replace('\\', "/");
        i += 1;
        let mut content = Vec::new();
        let mut open_fence: Option<(char, usize)> = None;
        let mut closed = false;
        while i < lines.len() {
            let line = lines[i];
            i += 1;
            if let Some((ch, len)) = fence(line) {
                match open_fence {
                    None => open_fence = Some((ch, len)),
                    Some((open_ch, open_len))
                        if ch == open_ch
                            && len >= open_len
                            && line.trim_start_matches(' ')[len..].trim().is_empty() =>
                    {
                        open_fence = None;
                    }
                    _ => {}
                }
            } else if open_fence.is_none() && is_closer(line) {
                closed = true;
                break;
            }
            content.push(line);
        }
        let label = if path.is_empty() { "(unnamed)" } else { &path };
        if !closed {
            out.warnings.push(format!(
                "FILE block \"{label}\" was not closed before end of stream, likely truncation."
            ));
            if is_safe_wiki_path(&path) {
                out.truncated_paths.push(path);
            }
        } else if path.is_empty() {
            out.warnings
                .push("FILE block with empty path skipped.".to_string());
        } else if !is_safe_wiki_path(&path) {
            out.warnings.push(format!(
                "FILE block with unsafe path \"{path}\" rejected (must be a Markdown file under wiki/)."
            ));
        } else {
            out.blocks.push(FileBlock {
                path,
                content: content.join("\n").trim().to_string(),
            });
        }
    }
    out
}
