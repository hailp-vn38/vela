//! Auto compaction: pick the settled exchange prefix of the current context (including the
//! prefix of the active turn), build the summarizer input and estimate request size. Pure:
//! no I/O and no transcript writes.
//!
//! Invariant: the frontier always falls on an exchange boundary, so a tool call and its
//! result are never split; an unfinished exchange is never summarized (no invented outcome);
//! the original transcript is kept.

use crate::ModelRequest;
use crate::run::executor::truncate_utf8;
use crate::store::{Context, TranscriptEntry};

/// Clip each item fed to the summarizer so the summary step cannot overflow itself.
const SUMMARY_INPUT_ITEM_BYTES: usize = 4 * 1024;
/// Cap on the objective stored in a checkpoint.
const OBJECTIVE_MAX_BYTES: usize = 16 * 1024;
/// Rough estimate, stated as *estimated*: ~4 bytes per token.
const BYTES_PER_TOKEN: usize = 4;

pub(crate) const SUMMARY_SYSTEM: &str = "You condense the earlier part of a long agent \
conversation so the work can continue. Write a compact summary that preserves: the user's \
objective, decisions made and why, key evidence and findings, files/artifacts and other \
identifiers that were mentioned, completed work and the work still remaining. Do not invent \
facts or tool outcomes; if an outcome is unknown say so. Do not call tools. Reply with the \
summary text only.";

/// An inseparable exchange: a user input, a final answer, or an assistant tool-call message
/// with all of its tool results.
struct Unit<'a> {
    start: u64,
    entries: Vec<&'a TranscriptEntry>,
    settled: bool,
}

fn units(context: &Context) -> Vec<Unit<'_>> {
    let entries = &context.entries;
    let mut out = Vec::new();
    let mut i = 0;
    while i < entries.len() {
        let (seq, entry) = (&entries[i].0, &entries[i].1);
        match entry {
            TranscriptEntry::Assistant { calls, .. } if !calls.is_empty() => {
                let mut end = i + 1;
                while matches!(entries.get(end), Some((_, TranscriptEntry::Tool { .. }))) {
                    end += 1;
                }
                let settled = calls.iter().all(|c| {
                    entries[i + 1..end].iter().any(
                        |(_, e)| matches!(e, TranscriptEntry::Tool { call_id, .. } if *call_id == c.id),
                    )
                });
                out.push(Unit {
                    start: *seq,
                    entries: entries[i..end].iter().map(|(_, e)| e).collect(),
                    settled,
                });
                i = end;
            }
            // An orphan result shares the fate of the exchange already dropped from the context.
            _ => {
                out.push(Unit {
                    start: *seq,
                    entries: vec![entry],
                    settled: !matches!(entry, TranscriptEntry::Tool { .. }),
                });
                i += 1;
            }
        }
    }
    out
}

/// Plan for compacting one prefix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Plan {
    /// Text for the summarizer (previous summary + settled exchanges of the prefix).
    pub input: String,
    /// First entry kept verbatim (an exchange boundary).
    pub keep_from_sequence: u64,
    pub objective: Option<String>,
}

/// Pick a prefix to compact, keeping the last `keep_recent` exchanges. `None`: nothing to
/// compact yet, so the caller cannot shrink the context further.
pub(crate) fn plan(context: &Context, keep_recent: usize) -> Option<Plan> {
    let all = units(context);
    let split = all.len().checked_sub(keep_recent.max(1))?;
    if split == 0 {
        return None;
    }
    let (prefix, tail) = all.split_at(split);
    let keep_from_sequence = tail.first()?.start;

    // Objective = the latest user input of the whole context. If it stays verbatim in the kept
    // tail it need not be repeated; if it fell into the prefix it is carried over verbatim.
    let kept_has_user = tail
        .iter()
        .any(|u| matches!(u.entries[0], TranscriptEntry::User(_)));
    let objective = if kept_has_user {
        None
    } else {
        prefix
            .iter()
            .rev()
            .find_map(|u| match u.entries[0] {
                TranscriptEntry::User(t) => Some(t.clone()),
                _ => None,
            })
            .or_else(|| {
                context
                    .checkpoint
                    .as_ref()
                    .and_then(|c| c.objective.clone())
            })
            .map(|t| truncate_utf8(&t, OBJECTIVE_MAX_BYTES))
    };

    let mut input = String::new();
    if let Some(c) = &context.checkpoint {
        input.push_str("<previous_summary>\n");
        input.push_str(&c.summary);
        input.push_str("\n</previous_summary>\n");
    }
    input.push_str("<conversation>\n");
    let mut any = false;
    for unit in prefix.iter().filter(|u| u.settled) {
        for entry in &unit.entries {
            any = true;
            render(&mut input, entry);
        }
    }
    input.push_str("</conversation>");
    if !any && context.checkpoint.is_none() {
        return None;
    }
    Some(Plan {
        input,
        keep_from_sequence,
        objective,
    })
}

fn render(out: &mut String, entry: &TranscriptEntry) {
    let clip = |t: &str| truncate_utf8(t, SUMMARY_INPUT_ITEM_BYTES);
    match entry {
        TranscriptEntry::User(t) => out.push_str(&format!("[user] {}\n", clip(t))),
        TranscriptEntry::Assistant { text, calls } => {
            let clean = crate::strip_thinking_blocks(text);
            if !clean.trim().is_empty() {
                out.push_str(&format!("[assistant] {}\n", clip(&clean)));
            }
            for c in calls {
                out.push_str(&format!(
                    "[assistant called {}] {}\n",
                    c.name,
                    clip(&c.arguments.to_string())
                ));
            }
        }
        TranscriptEntry::Tool {
            tool_name, text, ..
        } => out.push_str(&format!("[result of {tool_name}] {}\n", clip(text))),
    }
}

/// Estimated tokens (not a measurement) of system + tool schemas + history.
pub(crate) fn estimate_tokens(request: &ModelRequest) -> usize {
    let tools: usize = request
        .tools
        .iter()
        .map(|t| t.name.len() + t.description.len() + t.input_schema.to_string().len())
        .sum();
    let messages: usize = request
        .messages
        .iter()
        .map(|m| {
            m.text.len()
                + m.tool_calls
                    .iter()
                    .map(|c| c.name.len() + c.arguments.to_string().len())
                    .sum::<usize>()
        })
        .sum();
    (request.system.len() + tools + messages).div_ceil(BYTES_PER_TOKEN)
}

#[cfg(test)]
mod tests;
