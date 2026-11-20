//! Bounded limits and terminal failure classes for a Tool-round Executor.
use std::time::Duration;

/// The three policy caps the Tool-round Executor runs under.
///
/// These arrive already validated from the configuration layer, which is the only place their
/// bounds are checked: a session that holds one of these has a deployment that either started or
/// failed to start, so nothing downstream re-derives or re-checks them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolRoundLimits {
    /// How many ToolCalls one LLM round may contain.  Checked against the whole round before call
    /// one, so a round that exceeds it executes nothing at all.
    pub max_calls_per_round: usize,
    /// How many tool rounds one Conversational Turn may continue past its first.
    pub max_rounds_per_turn: usize,
    /// The Tool Execution Budget: what one turn may spend on tool work in total, starting at its
    /// first ToolCall.
    pub execution_budget: Duration,
}

impl ToolRoundLimits {
    pub fn from_config(config: &crate::config::LlmToolsConfig) -> Self {
        Self {
            max_calls_per_round: config.max_calls_per_round,
            max_rounds_per_turn: config.max_rounds_per_turn,
            execution_budget: Duration::from_millis(config.execution_budget_ms),
        }
    }
}

impl Default for ToolRoundLimits {
    fn default() -> Self {
        Self::from_config(&crate::config::LlmToolsConfig::default())
    }
}

/// Why a Conversational Turn stopped without continuing.
///
/// Each of these is reached before the work it bounds could have started, so none of them has a
/// matching completed ToolCall to report as a result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolRoundFailure {
    /// The round asked for more calls than `max_calls_per_round` allows.  No call in the round ran.
    CallLimitExceeded,
    /// The turn has continued as many tool rounds as `max_rounds_per_turn` allows.  The check runs
    /// before the next round's request is sent, so no further call starts.
    RoundLimitExceeded,
    /// The turn's Tool Execution Budget ran out.  Whether it ran out before the next call or while
    /// one was in flight, the outcome for the model is the same — a turn with no tool time left —
    /// so it is one class, reported as one bounded string.
    ExecutionBudgetExceeded,
    /// The application closed its admission gate.  This is not a per-turn budget like the classes
    /// above: it is one application-wide decision that outlives every turn, and it reaches a round
    /// that was already running when the gate closed.  It is its own class rather than an
    /// "unavailable" result because nothing was attempted — no call, no request, no ToolResult.
    ShuttingDown,
}

impl ToolRoundFailure {
    /// The single bounded spelling this failure is logged and reported as.
    pub fn code(self) -> &'static str {
        match self {
            Self::CallLimitExceeded => "tool_call_limit_exceeded",
            Self::RoundLimitExceeded => "tool_round_limit_exceeded",
            Self::ExecutionBudgetExceeded => "tool_execution_budget_exceeded",
            Self::ShuttingDown => "tool_round_shutting_down",
        }
    }
}
