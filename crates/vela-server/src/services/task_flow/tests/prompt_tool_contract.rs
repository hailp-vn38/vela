//! Every tool name a default prompt or built-in skill mentions must exist in the tool catalog.
//! Only names are compared, not schemas.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use regex::Regex;
use wiki::{Wiki, WikiConfig};

/// Names that look like `wiki_*` tools but are agent ids or tool parameters.
const NOT_WIKI_TOOLS: &[&str] = &[
    "wiki_root",
    "wiki_ingestor",
    "wiki_curator",
    "wiki_researcher",
    // Parameter of `wiki_ingest_source`, not a tool.
    "wiki_markdown_body",
];

/// Task tools (names from the ticket 19 catalog). Replace with
/// `orchestrator::task::tools::definitions` in ticket 25.
const TASK_TOOLS: &[&str] = &[
    "task_create",
    "task_followup",
    "task_list",
    "task_detail",
    "task_cancel",
    "task_delete",
    "reminder_create",
    "reminder_list",
    "reminder_complete",
    "reminder_delete",
];

/// Agent ids that match `reminder_*` but are not tools.
const NOT_TASK_TOOLS: &[&str] = &["reminder_planner"];

fn markdown_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            markdown_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "md") {
            out.push(path);
        }
    }
}

fn missing_tool_names(files: &[PathBuf], pattern: &str, known: &BTreeSet<String>) -> Vec<String> {
    let pattern = Regex::new(pattern).unwrap();
    let mut missing = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(file).unwrap();
        for name in pattern.find_iter(&text).map(|m| m.as_str()) {
            if !known.contains(name) {
                missing.push(format!("{}: unknown tool `{name}`", file.display()));
            }
        }
    }
    missing.sort();
    missing.dedup();
    missing
}

fn prompt_files() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    markdown_files(&root.join("prompts"), &mut files);
    markdown_files(&root.join("builtin-skills"), &mut files);
    assert!(!files.is_empty());
    files
}

#[test]
fn prompts_only_name_wiki_tools_that_exist() {
    let root = tempfile::tempdir().unwrap();
    let wiki = Wiki::builder(WikiConfig::new(root.path())).open().unwrap();
    let known: BTreeSet<String> = wiki
        .tools()
        .definitions()
        .into_iter()
        .map(|tool| tool.name)
        .chain(NOT_WIKI_TOOLS.iter().map(|name| (*name).to_owned()))
        .collect();
    let missing = missing_tool_names(&prompt_files(), r"\bwiki_[a-z_]+\b", &known);
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

#[test]
fn prompts_only_name_task_tools_that_exist() {
    let known: BTreeSet<String> = TASK_TOOLS
        .iter()
        .chain(NOT_TASK_TOOLS)
        .map(|name| (*name).to_owned())
        .collect();
    let missing = missing_tool_names(&prompt_files(), r"\b(?:task|reminder)_[a-z_]+\b", &known);
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}
