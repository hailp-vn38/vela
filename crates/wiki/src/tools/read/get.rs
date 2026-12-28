use crate::tools::paths::{read_path, str_arg, usize_arg};
use crate::tools::result::json_prefix;
use crate::tools::{ReadBudget, ToolError, ToolResult};
use crate::{Scope, TreeNode, Wiki};
use serde_json::{Value, json};

const DEFAULT_MAX_BYTES: usize = 65_536;
/// Room `wiki_get` keeps for the header, footer and metadata around the lines (paths excepted).
const GET_OVERHEAD_CHARS: usize = 512;

/// Up to `max_lines` lines from `from_line` (1-indexed), optionally numbered.
fn window(text: &str, from_line: Option<usize>, max_lines: usize, numbered: bool) -> Vec<String> {
    let start = from_line.unwrap_or(1).max(1) - 1;
    text.lines()
        .enumerate()
        .skip(start)
        .take(max_lines)
        .map(|(index, line)| {
            if numbered {
                format!("{}: {line}", index + 1)
            } else {
                line.to_owned()
            }
        })
        .collect()
}

/// The leading lines that fit in `room`, how many they are, and whether text was left out.
/// A first line too long on its own is cut, so a read always moves forward.
fn fit(lines: &[String], room: usize) -> (String, usize, bool) {
    let mut body = String::new();
    let mut used = 0;
    for (index, line) in lines.iter().enumerate() {
        let (end, len) = json_prefix(line, room.saturating_sub(used));
        if end < line.len() {
            if index > 0 {
                return (body, index, true);
            }
            return (format!("{}...[truncated]", &line[..end]), 1, true);
        }
        if index > 0 {
            body.push('\n');
        }
        body.push_str(line);
        used += len + 2;
    }
    (body, lines.len(), false)
}

pub(in crate::tools) fn get(
    wiki: &Wiki,
    budget: &ReadBudget,
    args: &Value,
) -> Result<ToolResult, ToolError> {
    let path = read_path(str_arg(args, "file")?)?;
    let page = wiki.files().read(&path)?;
    let lines = page.content.lines().count();
    let max_lines = usize_arg(args, "max_lines").unwrap_or(budget.default_lines);
    let numbered = args.get("line_numbers").and_then(Value::as_bool) == Some(true);
    let first = usize_arg(args, "from_line").unwrap_or(1).max(1);
    let wanted = window(&page.content, Some(first), max_lines, numbered);
    let room = budget
        .max_window_chars
        .saturating_sub(GET_OVERHEAD_CHARS + 2 * page.path.len());
    let (body, shown, cut) = fit(&wanted, room);
    let next = first.saturating_add(shown);
    // The ingest prompt tells the agent to keep reading while this footer is present.
    let footer = if shown > 0 && next <= lines {
        format!(
            "\n\n… [Đã đọc dòng {first}-{} trên tổng {lines} dòng; đọc tiếp với from_line={next}]",
            next - 1
        )
    } else {
        String::new()
    };
    let mut result = ToolResult::new(
        "wiki_get",
        format!(
            "FILE: {} (total_lines: {lines})\n\n{body}{footer}",
            page.path
        ),
        json!({"rel_path": page.path, "revision": page.revision.0, "line_count": lines}),
    );
    result.truncated = cut;
    Ok(result)
}

pub(in crate::tools) fn multi_get(
    wiki: &Wiki,
    budget: &ReadBudget,
    args: &Value,
) -> Result<ToolResult, ToolError> {
    let pattern = str_arg(args, "pattern")?;
    let max_bytes = usize_arg(args, "max_bytes").unwrap_or(DEFAULT_MAX_BYTES);
    let max_lines = usize_arg(args, "max_lines").unwrap_or(budget.default_lines);
    let numbered = args.get("line_numbers").and_then(Value::as_bool) == Some(true);
    let mut sections = Vec::new();
    let mut files = Vec::new();
    for path in expand(wiki, pattern)? {
        let page = wiki.files().read(&path)?;
        let skipped = page.content.len() > max_bytes;
        files.push(json!({"rel_path": page.path, "skipped": skipped}));
        let body = if skipped {
            format!("[skipped: larger than {max_bytes} bytes]")
        } else {
            window(&page.content, None, max_lines, numbered).join("\n")
        };
        sections.push(format!("FILE: {}\n\n{body}", page.path));
    }
    Ok(ToolResult::new(
        "wiki_multi_get",
        sections.join("\n\n---\n\n"),
        json!({"count": files.len(), "files": files}),
    ))
}

/// Paths named by a comma-separated list whose items may be globs.
fn expand(wiki: &Wiki, pattern: &str) -> Result<Vec<String>, ToolError> {
    let mut paths = Vec::new();
    for item in pattern.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if item.contains('*') {
            let mut all = Vec::new();
            collect_files(&wiki.files().tree(Scope::All)?, &mut all);
            let pattern: Vec<char> = item.trim_start_matches('/').chars().collect();
            paths.extend(
                all.into_iter()
                    .filter(|path| matches(&pattern, &path.chars().collect::<Vec<_>>())),
            );
        } else {
            paths.push(read_path(item)?);
        }
    }
    Ok(paths)
}

fn collect_files(node: &TreeNode, out: &mut Vec<String>) {
    if node.is_directory {
        node.children
            .iter()
            .for_each(|child| collect_files(child, out));
    } else {
        out.push(node.path.clone());
    }
}

/// `*` matches within one path segment, `**` across segments.
fn matches(pattern: &[char], text: &[char]) -> bool {
    match pattern.first() {
        None => text.is_empty(),
        Some('*') => {
            let deep = pattern.get(1) == Some(&'*');
            let rest = &pattern[if deep { 2 } else { 1 }..];
            (0..=text.len())
                .take_while(|&end| deep || !text[..end].contains(&'/'))
                .any(|end| matches(rest, &text[end..]))
        }
        Some(c) => text.first() == Some(c) && matches(&pattern[1..], &text[1..]),
    }
}
