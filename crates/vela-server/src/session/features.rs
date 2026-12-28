//! What a Voice Session turns on, negotiated once from the ClientHello and the connection kind.
//!
//! Every rule that combines a client opt-in with who is connecting lives here, so the socket task
//! only asks one value instead of re-deriving each flag inline.
use crate::protocol::ClientFeatures;

/// Who is on the other end of the socket, as admission resolved it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionKind {
    /// A physical or unknown Device using the Voice bearer.
    Device,
    /// The Web Assistant (a Virtual Device admitted with a one-time ticket).
    WebAssistant,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SessionFeatures {
    /// Direct speech/reminder metadata on `tts` start/stop frames.
    pub direct_metadata: bool,
    /// Bounded `turn` status frames.
    pub turn_status: bool,
    /// A turn that fails without an answer ends with a short tone.
    pub error_tone: bool,
    /// Server-owned tool execution status frames.
    pub tool_status: bool,
    /// Bounded `pipeline` status frames.
    pub pipeline_status: bool,
    /// Bounded `speaker` Observe status frames.
    pub speaker_status: bool,
    /// The client claims acoustic echo cancellation (input to the barge-in policy).
    pub client_aec: bool,
    /// The client advertised Device MCP and may host Device tools.
    pub device_mcp: bool,
    /// This session takes part in the Device reminder protocol.
    pub reminders: bool,
    /// This session is registered as its Device's active session (replacement, push, presence).
    pub registered: bool,
}

impl SessionFeatures {
    pub fn negotiate(kind: ConnectionKind, client: &ClientFeatures) -> Self {
        let web = kind == ConnectionKind::WebAssistant;
        Self {
            direct_metadata: client.direct_tts || client.reminders,
            // Only the Web Assistant renders turn status.
            turn_status: web && client.turn_status,
            // The Web Assistant shows the failure as text.
            error_tone: !web,
            // The Web Assistant must observe server-owned tool execution even if its ClientHello
            // predates the optional feature; a Device opts in.
            tool_status: web || client.tool_status,
            pipeline_status: client.pipeline_status,
            speaker_status: client.speaker_status,
            client_aec: client.aec,
            // The Web Assistant never hosts Device tools.
            device_mcp: client.mcp && !web,
            reminders: client.reminders,
            // A Web Assistant tab takes part only when it opted into reminders, so plain chat
            // tabs never replace each other in the registry.
            registered: !web || client.reminders,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(edit: impl FnOnce(&mut ClientFeatures)) -> ClientFeatures {
        let mut features = ClientFeatures::default();
        edit(&mut features);
        features
    }

    #[test]
    fn web_assistant_sees_tool_status_without_opt_in() {
        let none = ClientFeatures::default();
        assert!(SessionFeatures::negotiate(ConnectionKind::WebAssistant, &none).tool_status);
        assert!(!SessionFeatures::negotiate(ConnectionKind::Device, &none).tool_status);
        let opted = client(|f| f.tool_status = true);
        assert!(SessionFeatures::negotiate(ConnectionKind::Device, &opted).tool_status);
    }

    #[test]
    fn turn_status_is_web_assistant_only() {
        let opted = client(|f| f.turn_status = true);
        assert!(SessionFeatures::negotiate(ConnectionKind::WebAssistant, &opted).turn_status);
        assert!(!SessionFeatures::negotiate(ConnectionKind::Device, &opted).turn_status);
    }

    #[test]
    fn device_mcp_is_device_only() {
        let opted = client(|f| f.mcp = true);
        assert!(SessionFeatures::negotiate(ConnectionKind::Device, &opted).device_mcp);
        assert!(!SessionFeatures::negotiate(ConnectionKind::WebAssistant, &opted).device_mcp);
    }

    #[test]
    fn direct_metadata_follows_direct_tts_or_reminders() {
        let none = ClientFeatures::default();
        assert!(!SessionFeatures::negotiate(ConnectionKind::Device, &none).direct_metadata);
        for opted in [
            client(|f| f.direct_tts = true),
            client(|f| f.reminders = true),
        ] {
            assert!(SessionFeatures::negotiate(ConnectionKind::Device, &opted).direct_metadata);
        }
    }

    #[test]
    fn devices_always_register_web_assistant_only_with_reminders() {
        let none = ClientFeatures::default();
        assert!(SessionFeatures::negotiate(ConnectionKind::Device, &none).registered);
        assert!(!SessionFeatures::negotiate(ConnectionKind::WebAssistant, &none).registered);
        let reminders = client(|f| f.reminders = true);
        let web = SessionFeatures::negotiate(ConnectionKind::WebAssistant, &reminders);
        assert!(web.registered && web.reminders);
    }
}
