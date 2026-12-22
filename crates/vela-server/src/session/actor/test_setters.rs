//! Adjusts an already built actor. Production states all of this in [`SessionSpec`] instead.
use super::*;

impl SessionActor {
    pub(super) fn with_job_submit(
        mut self,
        job_submit: Option<crate::services::task_flow::VoiceTaskSubmit>,
    ) -> Self {
        self.job_submit = job_submit;
        self.rebuild_tool_catalog();
        self
    }

    pub(super) fn with_reminder_tools(
        mut self,
        reminder_tools: Option<crate::services::notifications::SessionReminderTools>,
    ) -> Self {
        self.reminder_tools = reminder_tools;
        self.rebuild_tool_catalog();
        self
    }

    pub(super) fn with_session_memory(
        mut self,
        session_memory: Option<crate::session::SessionMemory>,
    ) -> Self {
        self.session_memory = session_memory;
        self.rebuild_tool_catalog();
        self
    }

    pub(super) fn with_session_wiki(
        mut self,
        session_wiki: Option<std::sync::Arc<crate::tools::knowledge_mcp::KnowledgeMcp>>,
    ) -> Self {
        self.session_wiki = session_wiki;
        self.rebuild_tool_catalog();
        self
    }

    pub(super) fn with_admission_gate(mut self, gate: std::sync::Arc<AdmissionGate>) -> Self {
        self.admission_gate = gate;
        self
    }

    pub(super) fn with_voice_admission_wait(mut self, wait: Option<std::time::Duration>) -> Self {
        self.voice_admission_wait = wait;
        self.speech_output.set_voice_admission_wait(wait);
        self
    }

    pub(super) fn with_session_metrics(
        mut self,
        metrics: std::sync::Arc<crate::session::SessionMetrics>,
    ) -> Self {
        self.metrics = metrics;
        self
    }

    pub(super) fn with_system_mcp(mut self, system: Option<crate::tools::host::HostRoute>) -> Self {
        self.system_mcp = system;
        self.rebuild_tool_catalog();
        self
    }

    pub(super) fn with_job_mailbox(mut self, mailbox: mpsc::Sender<SessionEvent>) -> Self {
        self.job_mailbox = Some(mailbox.downgrade());
        self
    }

    pub(super) fn with_tool_status(mut self, enabled: bool) -> Self {
        self.tool_status = enabled;
        self
    }
}
