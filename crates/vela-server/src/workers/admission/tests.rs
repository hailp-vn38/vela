use super::*;
use std::time::{Duration, Instant};

#[test]
fn single_worker_allows_one_diagnostic_when_idle() {
    let gate = ProviderRuntimeAdmission::new(1, 1);
    let diagnostic = gate.try_admit(ProviderWorkloadClass::Diagnostic).unwrap();
    assert!(matches!(
        gate.try_admit(ProviderWorkloadClass::Background),
        Err(ProviderAdmissionError::Capacity)
    ));
    assert!(gate.try_admit(ProviderWorkloadClass::Diagnostic).is_err());
    assert!(gate.try_admit(ProviderWorkloadClass::Voice).is_err());
    drop(diagnostic);
    let voice = gate.try_admit(ProviderWorkloadClass::Voice).unwrap();
    assert!(gate.try_admit(ProviderWorkloadClass::Diagnostic).is_err());
    drop(voice);
    assert!(gate.try_admit(ProviderWorkloadClass::Diagnostic).is_ok());
}

#[test]
fn single_worker_idle_gate_admits_diagnostic_but_never_background() {
    let gate = ProviderRuntimeAdmission::new(1, 1);
    assert!(matches!(
        gate.try_admit(ProviderWorkloadClass::Background),
        Err(ProviderAdmissionError::Capacity)
    ));
    assert_eq!(gate.active_work(), 0);
    assert!(gate.try_admit(ProviderWorkloadClass::Diagnostic).is_ok());
}

#[test]
fn diagnostic_never_consumes_the_voice_reservation() {
    let gate = ProviderRuntimeAdmission::new(2, 1);
    let _diagnostic = gate.try_admit(ProviderWorkloadClass::Diagnostic).unwrap();
    assert!(matches!(
        gate.try_admit(ProviderWorkloadClass::Diagnostic),
        Err(ProviderAdmissionError::Capacity)
    ));
    assert!(gate.try_admit(ProviderWorkloadClass::Voice).is_ok());
}

#[test]
fn diagnostic_cannot_take_the_last_slot_after_voice_started() {
    let gate = ProviderRuntimeAdmission::new(2, 1);
    let _voice = gate.try_admit(ProviderWorkloadClass::Voice).unwrap();
    assert!(matches!(
        gate.try_admit(ProviderWorkloadClass::Diagnostic),
        Err(ProviderAdmissionError::Capacity)
    ));
}

#[test]
fn logical_views_have_independent_quotas_and_one_physical_limit() {
    let physical = ProviderRuntimeAdmission::new(3, 1);
    let first = ProviderRuntimeAdmission::new(2, 1).composed(&physical);
    let second = ProviderRuntimeAdmission::new(2, 1).composed(&physical);
    let a = first.try_admit(ProviderWorkloadClass::Voice).unwrap();
    let b = first.try_admit(ProviderWorkloadClass::Voice).unwrap();
    assert!(first.try_admit(ProviderWorkloadClass::Voice).is_err());
    let c = second.try_admit(ProviderWorkloadClass::Voice).unwrap();
    assert!(second.try_admit(ProviderWorkloadClass::Voice).is_err());
    drop(a);
    let d = second.try_admit(ProviderWorkloadClass::Voice).unwrap();
    assert!(second.try_admit(ProviderWorkloadClass::Voice).is_err());
    drop((b, c, d));
    assert_eq!(physical.active_work(), 0);
}

#[test]
fn s1_voice_wait_is_admitted_when_capacity_is_released_before_deadline() {
    let now = Instant::now();
    let gate = ProviderRuntimeAdmission::new(1, 1);
    let held = gate.try_admit(ProviderWorkloadClass::Voice).unwrap();
    let mut waiting = match gate.admit_voice(now, now + Duration::from_secs(1)) {
        VoiceAdmission::Waiting(waiting) => waiting,
        _ => panic!("expected a wait"),
    };

    drop(held);
    assert!(matches!(
        waiting.poll(now + Duration::from_millis(200)),
        AdmissionWaitPoll::Admitted(_)
    ));
}

#[test]
fn s2_voice_wait_is_refused_at_its_deadline() {
    let now = Instant::now();
    let gate = ProviderRuntimeAdmission::new(1, 1);
    let _held = gate.try_admit(ProviderWorkloadClass::Voice).unwrap();
    let deadline = now + Duration::from_secs(1);
    let mut waiting = match gate.admit_voice(now, deadline) {
        VoiceAdmission::Waiting(waiting) => waiting,
        _ => panic!("expected a wait"),
    };

    assert!(matches!(waiting.poll(deadline), AdmissionWaitPoll::Refused));
}

#[test]
fn s4_voice_waiters_are_admitted_in_arrival_order() {
    let now = Instant::now();
    let gate = ProviderRuntimeAdmission::new(1, 1);
    let held = gate.try_admit(ProviderWorkloadClass::Voice).unwrap();
    let deadline = now + Duration::from_secs(1);
    let mut first = match gate.admit_voice(now, deadline) {
        VoiceAdmission::Waiting(waiting) => waiting,
        _ => panic!("expected first waiter"),
    };
    let mut second = match gate.admit_voice(now, deadline) {
        VoiceAdmission::Waiting(waiting) => waiting,
        _ => panic!("expected second waiter"),
    };

    drop(held);
    let first_permit = match first.poll(now + Duration::from_millis(1)) {
        AdmissionWaitPoll::Admitted(permit) => permit,
        _ => panic!("first waiter should be admitted"),
    };
    assert!(matches!(
        second.poll(now + Duration::from_millis(1)),
        AdmissionWaitPoll::Pending
    ));
    drop(first_permit);
    assert!(matches!(
        second.poll(now + Duration::from_millis(2)),
        AdmissionWaitPoll::Admitted(_)
    ));
}

#[test]
fn s4b_new_voice_waiter_does_not_bypass_an_older_waiter() {
    let now = Instant::now();
    let gate = ProviderRuntimeAdmission::new(1, 1);
    let held = gate.try_admit(ProviderWorkloadClass::Voice).unwrap();
    let deadline = now + Duration::from_secs(1);
    let mut first = match gate.admit_voice(now, deadline) {
        VoiceAdmission::Waiting(waiting) => waiting,
        _ => panic!("expected first waiter"),
    };
    drop(held);

    let mut second = match gate.admit_voice(now + Duration::from_millis(1), deadline) {
        VoiceAdmission::Waiting(waiting) => waiting,
        _ => panic!("new arrival must wait behind the first"),
    };
    let first_permit = match first.poll(now + Duration::from_millis(1)) {
        AdmissionWaitPoll::Admitted(permit) => permit,
        _ => panic!("first waiter should be admitted"),
    };
    assert!(matches!(
        second.poll(now + Duration::from_millis(1)),
        AdmissionWaitPoll::Pending
    ));
    drop(first_permit);
}

#[test]
fn s5_waiting_voice_blocks_diagnostic_and_background_until_granted() {
    let now = Instant::now();
    let gate = ProviderRuntimeAdmission::new(1, 1);
    let held = gate.try_admit(ProviderWorkloadClass::Voice).unwrap();
    let deadline = now + Duration::from_secs(1);
    let mut waiting = match gate.admit_voice(now, deadline) {
        VoiceAdmission::Waiting(waiting) => waiting,
        _ => panic!("expected a wait"),
    };
    drop(held);

    assert!(matches!(
        gate.try_admit(ProviderWorkloadClass::Diagnostic),
        Err(ProviderAdmissionError::Capacity)
    ));
    assert!(matches!(
        gate.try_admit(ProviderWorkloadClass::Background),
        Err(ProviderAdmissionError::Capacity)
    ));
    assert!(matches!(
        waiting.poll(now + Duration::from_millis(1)),
        AdmissionWaitPoll::Admitted(_)
    ));
}

#[test]
fn s8_voice_wait_on_an_unshared_quota_does_not_block_another_quota() {
    let now = Instant::now();
    let x = ProviderRuntimeAdmission::new(1, 1);
    let y = ProviderRuntimeAdmission::new(1, 1);
    let _held_x = x.try_admit(ProviderWorkloadClass::Voice).unwrap();
    let mut waiting_x = match x.admit_voice(now, now + Duration::from_secs(1)) {
        VoiceAdmission::Waiting(waiting) => waiting,
        _ => panic!("expected X waiter"),
    };

    assert!(matches!(
        y.admit_voice(now, now + Duration::from_secs(1)),
        VoiceAdmission::Admitted(_)
    ));
    assert!(matches!(
        waiting_x.poll(now + Duration::from_millis(1)),
        AdmissionWaitPoll::Pending
    ));
}

#[test]
fn s8b_wait_on_one_quota_blocks_later_operation_sharing_another_quota() {
    let now = Instant::now();
    let x = ProviderRuntimeAdmission::new(1, 1);
    let y = ProviderRuntimeAdmission::new(1, 1);
    let _held_x = x.try_admit(ProviderWorkloadClass::Voice).unwrap();
    let a_view = x.composed(&y);
    let b_view = y.clone();
    let mut first = match a_view.admit_voice(now, now + Duration::from_secs(1)) {
        VoiceAdmission::Waiting(waiting) => waiting,
        _ => panic!("expected composed waiter"),
    };
    let mut second = match b_view.admit_voice(now, now + Duration::from_secs(1)) {
        VoiceAdmission::Waiting(waiting) => waiting,
        _ => panic!("shared Y quota must keep later operation waiting"),
    };

    assert!(matches!(
        first.poll(now + Duration::from_millis(1)),
        AdmissionWaitPoll::Pending
    ));
    assert!(matches!(
        second.poll(now + Duration::from_millis(1)),
        AdmissionWaitPoll::Pending
    ));
}

#[test]
fn w4_dropping_a_waiter_removes_it_from_the_queue() {
    let now = Instant::now();
    let gate = ProviderRuntimeAdmission::new(1, 1);
    let held = gate.try_admit(ProviderWorkloadClass::Voice).unwrap();
    let deadline = now + Duration::from_secs(1);
    let abandoned = match gate.admit_voice(now, deadline) {
        VoiceAdmission::Waiting(waiting) => waiting,
        _ => panic!("expected abandoned waiter"),
    };
    let mut next = match gate.admit_voice(now, deadline) {
        VoiceAdmission::Waiting(waiting) => waiting,
        _ => panic!("expected next waiter"),
    };
    drop(abandoned);
    drop(held);

    assert!(matches!(
        next.poll(now + Duration::from_millis(1)),
        AdmissionWaitPoll::Admitted(_)
    ));
}

#[test]
fn s10_closing_admission_refuses_waiters_on_their_next_poll() {
    let now = Instant::now();
    let gate = ProviderRuntimeAdmission::new(1, 1);
    let _held = gate.try_admit(ProviderWorkloadClass::Voice).unwrap();
    let mut waiting = match gate.admit_voice(now, now + Duration::from_secs(1)) {
        VoiceAdmission::Waiting(waiting) => waiting,
        _ => panic!("expected a wait"),
    };

    gate.close();
    assert!(matches!(
        waiting.poll(now + Duration::from_millis(1)),
        AdmissionWaitPoll::Refused
    ));
    assert!(matches!(
        gate.admit_voice(now + Duration::from_millis(1), now + Duration::from_secs(1)),
        VoiceAdmission::Refused
    ));
}

#[test]
fn closing_a_composed_admission_refuses_its_wait_without_closing_borrowed_quota() {
    let now = Instant::now();
    let logical = ProviderRuntimeAdmission::new(1, 1);
    let shared = ProviderRuntimeAdmission::new(2, 1);
    let view = logical.composed(&shared);
    let held = view.try_admit(ProviderWorkloadClass::Voice).unwrap();
    let mut waiting = match view.admit_voice(now, now + Duration::from_secs(1)) {
        VoiceAdmission::Waiting(waiting) => waiting,
        _ => panic!("occupied composed quota should create a wait"),
    };

    logical.close();
    assert!(matches!(
        waiting.poll(now + Duration::from_millis(1)),
        AdmissionWaitPoll::Refused
    ));
    drop(held);
    assert!(shared.try_admit(ProviderWorkloadClass::Voice).is_ok());
}

#[test]
fn available_voice_capacity_is_admitted_without_a_wait() {
    let now = Instant::now();
    let gate = ProviderRuntimeAdmission::new(1, 1);

    assert!(matches!(
        gate.admit_voice(now, now + Duration::from_secs(1)),
        VoiceAdmission::Admitted(_)
    ));
}

#[test]
fn unmigrated_voice_try_admit_stays_fail_fast_beside_a_pending_wait() {
    let now = Instant::now();
    let gate = ProviderRuntimeAdmission::new(2, 1);
    let held = gate.try_admit(ProviderWorkloadClass::Voice).unwrap();
    let second = gate.try_admit(ProviderWorkloadClass::Voice).unwrap();
    let mut waiting = match gate.admit_voice(now, now + Duration::from_secs(1)) {
        VoiceAdmission::Waiting(waiting) => waiting,
        _ => panic!("full quota should create a wait"),
    };
    drop(second);

    // Issue 02 step 5: ASR, VAD and Speaker keep their existing fail-fast admission.
    let unmigrated = gate.try_admit(ProviderWorkloadClass::Voice).unwrap();
    assert!(gate.try_admit(ProviderWorkloadClass::Voice).is_err());
    assert!(matches!(
        waiting.poll(now + Duration::from_millis(1)),
        AdmissionWaitPoll::Pending
    ));
    drop(unmigrated);
    drop(held);
    assert!(matches!(
        waiting.poll(now + Duration::from_millis(2)),
        AdmissionWaitPoll::Admitted(_)
    ));
}

#[test]
fn admission_wait_reports_elapsed_milliseconds_from_its_start() {
    let now = Instant::now();
    let gate = ProviderRuntimeAdmission::new(1, 1);
    let _held = gate.try_admit(ProviderWorkloadClass::Voice).unwrap();
    let waiting = match gate.admit_voice(now, now + Duration::from_secs(1)) {
        VoiceAdmission::Waiting(waiting) => waiting,
        _ => panic!("full quota should create a wait"),
    };

    assert_eq!(waiting.waited_ms(now + Duration::from_millis(250)), 250);
    assert_eq!(waiting.waited_ms(now - Duration::from_millis(1)), 0);
}
