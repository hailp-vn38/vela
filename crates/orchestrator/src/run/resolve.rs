//! Operator resolution of an interrupted invocation (outcome unknown).
use super::Orchestrator;
use super::executor::{Settled, ToolLimits};
use crate::error::{ErrorCode, OrchestratorError};
use crate::store::{CODE_NO_EFFECT, Resolution};
use crate::types::{OperatorContext, VerifiedToolResolution};

/// Cap on the audited evidence and operator id (characters).
const EVIDENCE_MAX_CHARS: usize = 2000;
const OPERATOR_ID_MAX_CHARS: usize = 128;

impl Orchestrator {
    /// Operator-only: resolve an `interrupted` invocation with a verified conclusion. Takes the
    /// internal `invocation_id` only. The tool result, the terminal update and the audit commit in
    /// one transaction **before** the supervisor resumes; the tool is never replayed.
    /// `ConfirmedNoEffect` becomes a technical failure. A resume that stays blocked (routing
    /// identity changed, another unresolved invocation) still records the resolution.
    pub async fn resolve_interrupted_invocation(
        &self,
        operator: &OperatorContext,
        session_id: &str,
        invocation_id: &str,
        decision: VerifiedToolResolution,
    ) -> Result<(), OrchestratorError> {
        // Resolution may create a new attempt: hold the admission gate so shutdown cannot close
        // in between and leave an orphan claim.
        let _gate = self.supervisor.admission().await?;
        if !operator.can_resolve_interrupted {
            return Err(OrchestratorError::new(
                ErrorCode::PermissionDenied,
                "the operator is not allowed to resolve interrupted invocations",
            ));
        }
        let invalid = |m: &str| OrchestratorError::new(ErrorCode::InvalidInput, m.to_owned());
        let clean = |s: &str, max: usize| {
            let t = s.trim();
            !t.is_empty() && t.chars().count() <= max && !t.chars().any(char::is_control)
        };
        if !clean(&operator.operator_id, OPERATOR_ID_MAX_CHARS) {
            return Err(invalid("operator_id must be 1..=128 printable characters"));
        }
        let (outcome_call_id, settled, evidence) = match decision {
            VerifiedToolResolution::ConfirmedCompleted { outcome, evidence } => {
                if let Some(ids) = outcome.metadata.get("artifact_ids") {
                    let Some(list) = ids.as_array() else {
                        return Err(invalid("metadata.artifact_ids must be an array of strings"));
                    };
                    let root = self
                        .store
                        .root_session_of(&operator.owner_id, &operator.workspace_id, session_id)
                        .await?;
                    for entry in list {
                        let Some(id) = entry.as_str().map(str::trim).filter(|s| !s.is_empty())
                        else {
                            return Err(invalid(
                                "metadata.artifact_ids entries must be non-empty strings",
                            ));
                        };
                        let verified = self
                            .artifacts
                            .verify_in_family(&operator.owner_id, &operator.workspace_id, &root, id)
                            .await;
                        if verified.is_err() {
                            return Err(invalid(
                                "confirmed outcome references an uncommitted, unauthorized, or corrupt artifact",
                            ));
                        }
                    }
                }
                let call_id = outcome.call_id.clone();
                let settled = ToolLimits::from_runtime(&self.runtime).settle(Ok(outcome));
                if settled.failed {
                    return Err(invalid(
                        "the confirmed outcome exceeds the persistence limits",
                    ));
                }
                (Some(call_id), settled, evidence)
            }
            VerifiedToolResolution::ConfirmedNoEffect { evidence } => (
                None,
                Settled::failure(
                    CODE_NO_EFFECT,
                    "the operator confirmed the tool had no effect; it was not replayed",
                ),
                evidence,
            ),
        };
        if !clean(&evidence, EVIDENCE_MAX_CHARS) {
            return Err(invalid("evidence must be 1..=2000 printable characters"));
        }
        let settled = crate::store::Settled {
            failed: settled.failed,
            model_text: settled.model_text,
            result_json: settled.result_json,
            error_code: settled.error_code,
        };
        self.store
            .resolve_invocation(
                (&operator.owner_id, &operator.workspace_id),
                session_id,
                invocation_id,
                &Resolution {
                    operator_id: operator.operator_id.trim().to_owned(),
                    evidence: evidence.trim().to_owned(),
                    outcome_call_id,
                    settled,
                },
            )
            .await?;
        tracing::info!(
            session_id,
            invocation_id,
            operator_id = %operator.operator_id.trim(),
            "interrupted invocation resolved by an operator"
        );
        self.emitter
            .committed_session(
                session_id,
                None,
                crate::feed::event::SESSION_CHANGED,
                serde_json::json!({"reason": "invocation_resolved", "invocation_id": invocation_id}),
            )
            .await;
        match self
            .recovery
            .after_resolution(&self.store, session_id)
            .await
        {
            Ok(report) if report.resumed > 0 => self.supervisor.notify(),
            Ok(_) => {}
            // The resolution is committed; the next startup recovers on its own.
            Err(_) => tracing::warn!(session_id, "resume after resolution could not be recorded"),
        }
        Ok(())
    }
}
