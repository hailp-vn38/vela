use super::*;

impl SessionActor {
    pub(crate) fn with_turn_status(mut self, enabled: bool) -> Self {
        self.turn_status = enabled;
        self
    }

    pub(super) fn emit_turn_status(&mut self, state: &'static str, reason: Option<&'static str>) {
        if !self.turn_status {
            return;
        }
        let payload = crate::protocol::downlink::TurnStatusFrame::new(
            &self.session_id,
            state,
            self.current_turn_id().map(TurnId::get),
            reason,
        )
        .to_json();
        if self.send_control(payload).is_err() {
            self.fail_closed();
        }
    }
}
