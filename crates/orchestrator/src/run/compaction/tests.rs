use super::*;
use crate::store::{Checkpoint, StoredToolCall};
use crate::{ModelMessage, ModelRole};

fn call(id: &str) -> StoredToolCall {
    StoredToolCall {
        id: id.into(),
        name: "t".into(),
        arguments: serde_json::json!({}),
        signature: None,
    }
}

fn tool(id: &str) -> TranscriptEntry {
    TranscriptEntry::Tool {
        call_id: id.into(),
        tool_name: "t".into(),
        text: format!("result-{id}"),
    }
}

fn assistant(calls: Vec<StoredToolCall>) -> TranscriptEntry {
    TranscriptEntry::Assistant {
        text: String::new(),
        calls,
    }
}

fn ctx(entries: Vec<TranscriptEntry>) -> Context {
    Context {
        checkpoint: None,
        entries: entries
            .into_iter()
            .enumerate()
            .map(|(i, e)| (i as u64 + 1, e))
            .collect(),
    }
}

#[test]
fn frontier_never_splits_a_tool_exchange_and_keeps_the_objective() {
    // 1 user, 2 assistant{a,b}, 3 tool a, 4 tool b, 5 assistant{c}, 6 tool c, 7 assistant{d}
    let c = ctx(vec![
        TranscriptEntry::User("OBJECTIVE".into()),
        assistant(vec![call("a"), call("b")]),
        tool("a"),
        tool("b"),
        assistant(vec![call("c")]),
        tool("c"),
        assistant(vec![call("d")]),
    ]);
    let p = plan(&c, 2).unwrap();
    // 4 units: user | {2,3,4} | {5,6} | {7 unfinished}; keep the last 2 → frontier = 5.
    assert_eq!(p.keep_from_sequence, 5);
    assert_eq!(p.objective.as_deref(), Some("OBJECTIVE"));
    assert!(p.input.contains("result-a") && p.input.contains("result-b"));
    assert!(!p.input.contains("result-c"), "kept tail is not summarized");
}

#[test]
fn objective_is_not_repeated_when_it_stays_verbatim() {
    let c = ctx(vec![
        assistant(vec![call("a")]),
        tool("a"),
        TranscriptEntry::User("now do this".into()),
        assistant(vec![call("b")]),
        tool("b"),
    ]);
    let p = plan(&c, 2).unwrap();
    assert_eq!(p.keep_from_sequence, 3);
    assert_eq!(p.objective, None);
}

#[test]
fn nothing_to_compact_when_everything_is_recent() {
    let c = ctx(vec![
        TranscriptEntry::User("x".into()),
        assistant(vec![call("a")]),
        tool("a"),
    ]);
    assert!(plan(&c, 2).is_none());
    assert!(plan(&Context::default(), 2).is_none());
}

#[test]
fn unsettled_exchange_is_never_summarized() {
    // Exchange missing the result of "b" (an interrupted earlier run).
    let c = ctx(vec![
        TranscriptEntry::User("go".into()),
        assistant(vec![call("a"), call("b")]),
        tool("a"),
        TranscriptEntry::User("two".into()),
        TranscriptEntry::User("three".into()),
    ]);
    let p = plan(&c, 2).unwrap();
    assert!(!p.input.contains("result-a"));
    assert!(p.input.contains("go"));
}

#[test]
fn second_compaction_carries_the_previous_summary_and_objective() {
    let mut c = ctx(vec![
        assistant(vec![call("a")]),
        tool("a"),
        assistant(vec![call("b")]),
        tool("b"),
    ]);
    c.checkpoint = Some(Checkpoint {
        summary: "EARLIER".into(),
        keep_from_sequence: 1,
        objective: Some("OBJ".into()),
    });
    let p = plan(&c, 1).unwrap();
    assert!(p.input.contains("EARLIER"));
    assert_eq!(p.objective.as_deref(), Some("OBJ"));
    assert_eq!(p.keep_from_sequence, 3);
}

#[test]
fn estimate_scales_with_content() {
    let mut r = ModelRequest {
        provider_id: "p".into(),
        model_id: "m".into(),
        system: "s".repeat(400),
        messages: vec![ModelMessage::text(ModelRole::User, "u".repeat(400))],
        tools: vec![],
        params: Default::default(),
        limits: Default::default(),
    };
    assert_eq!(estimate_tokens(&r), 200);
    r.messages
        .push(ModelMessage::text(ModelRole::User, "x".repeat(400)));
    assert_eq!(estimate_tokens(&r), 300);
}
