//! Shared owner for asynchronous Tool Calls: cancellation, deadline and completion identity.

use super::*;

use crate::{
    session::TurnId,
    tools::{builtin::BuiltinTool, outcome::ToolOutcome},
};
use std::{future::Future, time::Duration};
use tokio::time::timeout;

pub(in crate::session::actor) struct AsyncCallSpec {
    pub(in crate::session::actor) budget: Duration,
    pub(in crate::session::actor) source: ToolSource,
    /// Code to return when the turn or runtime is unavailable.
    pub(in crate::session::actor) unavailable: &'static str,
    /// Code to return when the call exceeds its round budget.
    pub(in crate::session::actor) timed_out: &'static str,
}

#[derive(Clone, Debug)]
pub(in crate::session::actor) enum ToolSource {
    Builtin(BuiltinTool),
    Device,
    System,
    Host(crate::tools::outcome::ToolSource),
    External { server_key: String },
}

pub(in crate::session::actor) struct AsyncCallCompletion {
    pub(super) turn_id: TurnId,
    pub(super) generation: u64,
    pub(super) call_id: String,
    pub(super) source: ToolSource,
    pub(super) outcome: ToolOutcome,
}

impl SessionActor {
    /// The one place asynchronous Tool Calls get a turn identity, cancellation boundary, deadline
    /// and bounded completion mailbox.
    pub(in crate::session::actor) fn spawn_tool_call<F>(
        &mut self,
        call: ToolCall,
        spec: AsyncCallSpec,
        work: F,
    ) where
        F: Future<Output = ToolOutcome> + Send + 'static,
    {
        let Some(turn) = self.turn.as_ref() else {
            self.complete_tool_call(call, ToolOutcome::failed(spec.unavailable));
            return;
        };
        let (turn_id, generation, cancellation) =
            (turn.turn_id, turn.generation, turn.cancellation.clone());
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            self.complete_tool_call(call, ToolOutcome::failed(spec.unavailable));
            return;
        };

        let completions = self.async_calls_tx.clone();
        let completion_call_id = call.id.clone();
        let AsyncCallSpec {
            budget,
            source,
            unavailable: _,
            timed_out,
        } = spec;
        runtime.spawn(async move {
            let outcome = tokio::select! {
                biased;
                () = cancellation.cancelled() => return,
                result = timeout(budget, work) => match result {
                    Ok(outcome) => outcome,
                    Err(_) => {
                        tracing::warn!(
                            event = "async_tool_deadline_exceeded",
                            turn_id = turn_id.get(),
                            generation,
                            source = ?source,
                            code = timed_out,
                            "Asynchronous Tool Call exceeded its round budget"
                        );
                        ToolOutcome::failed(timed_out)
                    }
                },
            };
            let completion = AsyncCallCompletion {
                turn_id,
                generation,
                call_id: completion_call_id,
                source,
                outcome,
            };
            if completions.try_send(completion).is_err() {
                tracing::warn!(
                    event = "async_tool_completion_undelivered",
                    turn_id = turn_id.get(),
                    generation,
                    "Asynchronous Tool Call completion could not enter its session mailbox"
                );
            }
        });
        if let Some(batch) = self.tool_batch.as_mut() {
            batch.in_flight = Some(InFlightAsyncCall {
                call,
                turn_id,
                generation,
            });
        }
    }

    /// Applies only the completion that still belongs to the active round. Source-specific receipt
    /// and telemetry work is kept in this one dispatch point.
    pub(in crate::session::actor) fn drain_async_call_completions(&mut self) {
        while let Ok(completion) = self.async_calls.try_recv() {
            let in_flight = self.tool_batch.as_ref().and_then(|batch| {
                batch.in_flight.as_ref().filter(|in_flight| {
                    in_flight.call.id == completion.call_id
                        && in_flight.turn_id == completion.turn_id
                        && in_flight.generation == completion.generation
                })
            });
            let Some(in_flight) = in_flight.map(|in_flight| in_flight.call.clone()) else {
                tracing::info!(
                    event = "async_tool_late_response_discarded",
                    generation = completion.generation,
                    turn_id = completion.turn_id.get(),
                    source = ?completion.source,
                    "Tool result arrived after its round ended and was discarded"
                );
                if let ToolSource::External { server_key } = &completion.source
                    && let Some(telemetry) = self.external_telemetry(server_key)
                {
                    telemetry.late_response_discarded(server_key);
                }
                continue;
            };

            match &completion.source {
                ToolSource::Builtin(BuiltinTool::Memory) if completion.outcome.ok => {
                    self.note_memory_receipt(&in_flight.name, completion.turn_id);
                }
                ToolSource::External { .. } => {
                    tracing::info!(
                        event = "external_tool_result_received",
                        generation = self.generation,
                        turn_id = self.current_turn_id().map(TurnId::get),
                        ok = completion.outcome.ok,
                        "External MCP tool result received"
                    );
                }
                _ => {}
            }
            self.complete_tool_call(in_flight, completion.outcome);
        }
    }

    fn external_telemetry(
        &self,
        server_key: &str,
    ) -> Option<std::sync::Arc<dyn crate::telemetry::Telemetry>> {
        self.external_mcp.telemetry_for_server(server_key)
    }
}
