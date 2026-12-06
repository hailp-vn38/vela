//! M7 gate: artifacts (scripted gateway, real SQLite, local `ArtifactStore`). Ported from the old
//! crate's `m7_artifacts`: scoped open and integrity (AT-40), `AgentResult` preview and
//! pagination (AT-42), fault windows, CAS and the startup orphan sweep (AT-47), quotas and limits,
//! consistent backup and restore, the three workload fixtures (playlist, document conversion,
//! media generation) and the long combined scenario. Deterministic fake gateway, not live evidence.
#[path = "m7_artifacts/cases1.rs"]
mod cases1;
#[path = "m7_artifacts/cases2.rs"]
mod cases2;
#[path = "m7_artifacts/cases3.rs"]
mod cases3;
#[path = "m7_artifacts/cases4.rs"]
mod cases4;
#[path = "m7_artifacts/cases5.rs"]
mod cases5;
#[path = "m7_artifacts/cases6.rs"]
mod cases6;
#[path = "m7_artifacts/cases7.rs"]
mod cases7;
#[path = "m7_artifacts/cases8.rs"]
mod cases8;
#[path = "m7_artifacts/cases9.rs"]
mod cases9;
#[path = "m7_artifacts/cases10.rs"]
mod cases10;
#[path = "m7_artifacts/support.rs"]
mod support;
