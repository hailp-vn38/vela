use super::*;

#[test]
fn snapshot_tracks_fixed_workload_and_outcome_samples() {
    let metrics = SessionMetrics::default();
    metrics.observe_voice_admission_wait(
        VoiceAdmissionWorkload::Tts,
        VoiceAdmissionOutcome::Granted,
        200,
    );
    metrics.observe_voice_admission_wait(
        VoiceAdmissionWorkload::Llm,
        VoiceAdmissionOutcome::Refused,
        1000,
    );

    let snapshot = metrics.snapshot();
    assert_eq!(
        snapshot["voice_admission_wait_ms"]["workloads"]["tts"]["granted"]["count"],
        1
    );
    assert_eq!(
        snapshot["voice_admission_wait_ms"]["workloads"]["tts"]["granted"]["sum_ms"],
        200
    );
    assert_eq!(
        snapshot["voice_admission_wait_ms"]["workloads"]["llm"]["refused"]["count"],
        1
    );
    assert_eq!(
        snapshot["voice_admission_wait_ms"]["workloads"]["llm"]["refused"]["sum_ms"],
        1000
    );
    assert_eq!(
        snapshot["voice_admission_wait_ms"]["workloads"]["llm"]["granted"]["count"],
        0
    );
    assert_eq!(
        snapshot["voice_admission_wait_ms"]["workloads"]["tts"]["refused"]["count"],
        0
    );
}
