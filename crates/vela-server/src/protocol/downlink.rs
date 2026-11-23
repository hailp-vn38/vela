//! Text frames a Voice Session sends during a Conversational Turn.
//!
//! Fields are declared in alphabetical order on purpose. These types replaced `serde_json::json!`
//! maps, whose keys serialize sorted, and declaring them in the same order keeps every frame
//! byte-identical on the wire. The tests below pin that.
use serde::Serialize;

/// `stt` (the accepted user text) and `llm` (one spoken segment of the model's answer).
#[derive(Debug, Serialize)]
pub struct TranscriptFrame<'a> {
    session_id: &'a str,
    text: &'a str,
    #[serde(rename = "type")]
    kind: &'static str,
}

impl<'a> TranscriptFrame<'a> {
    pub fn stt(session_id: &'a str, text: &'a str) -> Self {
        Self {
            session_id,
            text,
            kind: "stt",
        }
    }

    pub fn llm(session_id: &'a str, text: &'a str) -> Self {
        Self {
            session_id,
            text,
            kind: "llm",
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("transcript frame is serializable")
    }
}

/// Who asked for a direct (non-LLM) speech turn, as the client sees it on `tts` frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirectSpeechSource<'a> {
    pub request_id: &'a str,
    pub source: &'static str,
    /// `(reminder_id, attempt_id)` for a reminder playback.
    pub reminder: Option<(&'a str, &'a str)>,
}

/// A `tts` frame: `start`, `stop`, `sentence_start` or `result`.
#[derive(Debug, Serialize)]
pub struct TtsFrame<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    attempt_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    outcome: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reminder_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    request_id: Option<&'a str>,
    session_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<&'static str>,
    state: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<&'a str>,
    #[serde(rename = "type")]
    kind: &'static str,
}

impl<'a> TtsFrame<'a> {
    pub fn new(session_id: &'a str, state: &'a str) -> Self {
        Self {
            attempt_id: None,
            outcome: None,
            reason: None,
            reminder_id: None,
            request_id: None,
            session_id,
            source: None,
            state,
            text: None,
            kind: "tts",
        }
    }

    pub fn with_direct(mut self, direct: Option<DirectSpeechSource<'a>>) -> Self {
        if let Some(direct) = direct {
            self.request_id = Some(direct.request_id);
            self.source = Some(direct.source);
            if let Some((reminder_id, attempt_id)) = direct.reminder {
                self.reminder_id = Some(reminder_id);
                self.attempt_id = Some(attempt_id);
            }
        }
        self
    }

    pub fn with_text(mut self, text: &'a str) -> Self {
        self.text = Some(text);
        self
    }

    pub fn with_outcome(mut self, outcome: &'a str) -> Self {
        self.outcome = Some(outcome);
        self
    }

    pub fn with_reason(mut self, reason: &'a str) -> Self {
        self.reason = Some(reason);
        self
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("tts frame is serializable")
    }
}

/// A bounded `turn_status` frame (Web Assistant only).
#[derive(Debug, Serialize)]
pub struct TurnStatusFrame<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    outcome: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
    session_id: &'a str,
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    turn_id: Option<u64>,
    #[serde(rename = "type")]
    kind: &'static str,
}

impl<'a> TurnStatusFrame<'a> {
    /// A `completed` state always carries the `normal` outcome.
    pub fn new(
        session_id: &'a str,
        state: &'static str,
        turn_id: Option<u64>,
        reason: Option<&'static str>,
    ) -> Self {
        Self {
            outcome: (state == "completed").then_some("normal"),
            reason,
            session_id,
            state,
            turn_id,
            kind: "turn_status",
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("turn status frame is serializable")
    }
}

/// A server-owned tool execution status frame.
#[derive(Debug, Serialize)]
pub struct ToolStatusFrame<'a> {
    pub name: &'a str,
    pub session_id: &'a str,
    pub state: &'a str,
    pub turn_id: u64,
    #[serde(rename = "type")]
    kind: &'static str,
}

impl<'a> ToolStatusFrame<'a> {
    pub fn new(session_id: &'a str, turn_id: u64, name: &'a str, state: &'a str) -> Self {
        Self {
            name,
            session_id,
            state,
            turn_id,
            kind: "tool",
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("tool status frame is serializable")
    }
}

/// A bounded `speaker` Observe state frame. Carries no identity or score.
#[derive(Debug, Serialize)]
pub struct SpeakerStatusFrame {
    state: &'static str,
    #[serde(rename = "type")]
    kind: &'static str,
}

impl SpeakerStatusFrame {
    pub fn new(state: &'static str) -> Self {
        Self {
            state,
            kind: "speaker",
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("speaker status frame is serializable")
    }
}

/// A Device MCP JSON-RPC message wrapped for the Voice Protocol.
#[derive(Debug, Serialize)]
pub struct McpFrame<'a, P: Serialize> {
    payload: P,
    session_id: &'a str,
    #[serde(rename = "type")]
    kind: &'static str,
}

impl<'a, P: Serialize> McpFrame<'a, P> {
    pub fn new(session_id: &'a str, payload: P) -> Self {
        Self {
            payload,
            session_id,
            kind: "mcp",
        }
    }

    pub fn to_json(&self) -> Option<String> {
        serde_json::to_string(self).ok()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn status_and_mcp_frames_match_the_json_maps_they_replaced() {
        assert_eq!(
            ToolStatusFrame::new("s1", 4, "server_wiki_search", "started").to_json(),
            json!({"type": "tool", "session_id": "s1", "turn_id": 4,
                   "name": "server_wiki_search", "state": "started"})
            .to_string()
        );
        assert_eq!(
            SpeakerStatusFrame::new("verified").to_json(),
            json!({"type": "speaker", "state": "verified"}).to_string()
        );
        let payload = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
        assert_eq!(
            McpFrame::new("s1", &payload).to_json().unwrap(),
            json!({"type": "mcp", "session_id": "s1", "payload": payload}).to_string()
        );
    }

    use super::*;
    use serde_json::json;

    #[test]
    fn transcript_frames_match_the_json_maps_they_replaced() {
        assert_eq!(
            TranscriptFrame::stt("s1", "xin chào").to_json(),
            json!({"session_id": "s1", "type": "stt", "text": "xin chào"}).to_string()
        );
        assert_eq!(
            TranscriptFrame::llm("s1", "câu một").to_json(),
            json!({"session_id": "s1", "type": "llm", "text": "câu một"}).to_string()
        );
    }

    #[test]
    fn tts_frames_match_the_json_maps_they_replaced() {
        assert_eq!(
            TtsFrame::new("s1", "start").to_json(),
            json!({"session_id": "s1", "type": "tts", "state": "start"}).to_string()
        );
        assert_eq!(
            TtsFrame::new("s1", "sentence_start")
                .with_text("chào")
                .to_json(),
            json!({"session_id": "s1", "type": "tts", "state": "sentence_start", "text": "chào"})
                .to_string()
        );
        let reminder = DirectSpeechSource {
            request_id: "r1",
            source: "reminder",
            reminder: Some(("rem", "att")),
        };
        assert_eq!(
            TtsFrame::new("s1", "result")
                .with_direct(Some(reminder))
                .with_outcome("completed")
                .to_json(),
            json!({
                "session_id": "s1", "type": "tts", "state": "result", "request_id": "r1",
                "source": "reminder", "reminder_id": "rem", "attempt_id": "att",
                "outcome": "completed"
            })
            .to_string()
        );
        assert_eq!(
            TtsFrame::new("s1", "result")
                .with_direct(Some(DirectSpeechSource {
                    request_id: "rem-42",
                    source: "client_direct",
                    reminder: None,
                }))
                .with_outcome("rejected")
                .with_reason("session_busy")
                .to_json(),
            json!({
                "session_id": "s1", "type": "tts", "state": "result",
                "request_id": "rem-42", "source": "client_direct",
                "outcome": "rejected", "reason": "session_busy"
            })
            .to_string()
        );
    }

    #[test]
    fn turn_status_frames_match_the_json_maps_they_replaced() {
        assert_eq!(
            TurnStatusFrame::new("s1", "completed", Some(3), None).to_json(),
            json!({"type": "turn_status", "session_id": "s1", "state": "completed",
                   "turn_id": 3, "outcome": "normal"})
            .to_string()
        );
        assert_eq!(
            TurnStatusFrame::new("s1", "rejected", None, Some("active_turn_capacity")).to_json(),
            json!({"type": "turn_status", "session_id": "s1", "state": "rejected",
                   "reason": "active_turn_capacity"})
            .to_string()
        );
    }
}
