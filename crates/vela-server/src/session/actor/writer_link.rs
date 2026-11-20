//! The actor's side of the seam to the connection's WebSocket Writer.
//!
//! The writer arbitrates each turn's terminal playback outcome and reports it back as a
//! [`WriterEvent`]. The actor never decides that outcome itself; it only learns it here. Two
//! adapters sit at this seam:
//!
//! - [`WriterLink::Socket`]: a real writer reports outcomes on a bounded mailbox once `tts:stop`
//!   or the abort has crossed the wire;
//! - [`WriterLink::Loopback`]: no writer exists (actor-level tests read the lanes themselves), so
//!   a turn closes normally the moment its `FinishTurn` enters the control lane.
use super::{WriterEvent, WriterOutcomeProbe, WriterTurnOutcome};
use crate::session::TurnId;
use std::sync::Arc;
use tokio::sync::mpsc;

/// Why the actor is reading already-reported outcomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OutcomeDrain {
    /// The actor's own periodic step. A test harness may withhold outcomes from this path.
    Periodic,
    /// Every other drain, notably before new client intent is applied. Never withheld: a client
    /// that saw `tts:stop` is entitled to the next turn, so its outcome must be applied first.
    Always,
}

pub(super) enum WriterLink {
    Socket {
        events: mpsc::Receiver<WriterEvent>,
        /// Installed only by a test harness; see [`WriterOutcomeProbe`].
        probe: Option<Arc<dyn WriterOutcomeProbe>>,
    },
    Loopback,
}

impl WriterLink {
    pub(super) fn socket(
        events: mpsc::Receiver<WriterEvent>,
        probe: Option<Arc<dyn WriterOutcomeProbe>>,
    ) -> Self {
        Self::Socket { events, probe }
    }

    /// The next outcome the writer has already reported, without waiting.
    pub(super) fn try_next(&mut self, drain: OutcomeDrain) -> Option<WriterEvent> {
        match self {
            Self::Socket { events, probe } => {
                let withheld = drain == OutcomeDrain::Periodic
                    && probe
                        .as_ref()
                        .is_some_and(|probe| probe.holds_writer_outcomes());
                if withheld {
                    None
                } else {
                    events.try_recv().ok()
                }
            }
            Self::Loopback => None,
        }
    }

    /// The outcome that follows at once from `FinishTurn` entering the control lane, if no writer
    /// is going to report it.
    pub(super) fn closed_on_finish(&self, turn_id: TurnId) -> Option<WriterEvent> {
        match self {
            Self::Socket { .. } => None,
            Self::Loopback => Some(WriterEvent::TurnClosed {
                turn_id,
                outcome: WriterTurnOutcome::Normal,
            }),
        }
    }
}
