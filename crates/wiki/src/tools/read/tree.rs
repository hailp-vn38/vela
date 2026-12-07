use crate::tools::paths::{parse_scope, usize_arg};
use crate::tools::{ToolError, ToolResult};
use crate::{TreeNode, Wiki};
use serde_json::{Value, json};

pub(in crate::tools) fn tree(wiki: &Wiki, args: &Value) -> Result<ToolResult, ToolError> {
    let scope = parse_scope(args.get("scope").and_then(Value::as_str).unwrap_or("all"))?;
    let mut tree = wiki.files().tree(scope)?;
    if let Some(sub_path) = args
        .get("sub_path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|path| !path.is_empty() && *path != ".")
    {
        for part in sub_path.trim_matches('/').split('/') {
            tree = tree
                .children
                .into_iter()
                .find(|child| child.name == part)
                .ok_or_else(|| {
                    ToolError::InvalidArguments(format!("tree path not found: {sub_path}"))
                })?;
        }
    }
    if let Some(depth) = usize_arg(args, "max_depth") {
        limit_depth(&mut tree, depth);
    }
    let mut files = 0usize;
    let mut lines = String::new();
    render(&tree, "", true, &mut lines, &mut files);
    Ok(ToolResult::new(
        "wiki_tree",
        lines,
        json!({"tree": tree, "total_files": files}),
    ))
}

fn render(node: &TreeNode, prefix: &str, last: bool, out: &mut String, files: &mut usize) {
    out.push_str(prefix);
    out.push_str(if last { "└── " } else { "├── " });
    out.push_str(&node.name);
    if node.is_directory {
        out.push('/');
    } else {
        *files += 1;
    }
    out.push('\n');
    let next = format!("{prefix}{}", if last { "    " } else { "│   " });
    for (index, child) in node.children.iter().enumerate() {
        render(child, &next, index + 1 == node.children.len(), out, files);
    }
}

fn limit_depth(node: &mut TreeNode, depth: usize) {
    if depth == 0 {
        node.children.clear();
        return;
    }
    for child in &mut node.children {
        limit_depth(child, depth - 1);
    }
}
