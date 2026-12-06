use crate::tools::paths::{read_path, str_arg, usize_arg};
use crate::tools::{ReadBudget, ToolError, ToolResult};
use crate::{Scope, TreeNode, Wiki};
use serde_json::{Value, json};

const DEFAULT_MAX_BYTES: usize = 65_536;

/// Up to `max_lines` lines from `from_line` (1-indexed), optionally numbered.
fn window(text: &str, from_line: Option<usize>, max_lines: usize, numbered: bool) -> String {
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
        .collect::<Vec<_>>()
        .join("\n")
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
    let body = window(
        &page.content,
        usize_arg(args, "from_line"),
        max_lines,
        numbered,
    );
    Ok(ToolResult::new(
        "wiki_get",
        format!("FILE: {} (total_lines: {lines})\n\n{body}", page.path),
        json!({"rel_path": page.path, "revision": page.revision.0, "line_count": lines}),
    ))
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
            window(&page.content, None, max_lines, numbered)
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
