use std::sync::{Arc, atomic::Ordering};

use super::super::{AudioState, output};

#[test]
fn pull_flushes_a_new_epoch_before_honoring_pause_and_preserves_samples_while_paused() {
    let state = Arc::new(AudioState::new());
    let (mut input, mut output) = output::ring_with_state(8, Arc::clone(&state));
    assert_eq!(input.push_slice(&[1.0, 2.0, 3.0]), 3);
    let epoch = state.next_epoch();
    state.paused.store(true, Ordering::Release);

    let mut samples = [9.0; 3];
    assert_eq!(output.pull(&mut samples), 0);
    assert_eq!(samples, [0.0; 3]);
    assert_eq!(state.acked_epoch.load(Ordering::Acquire), epoch);

    assert_eq!(input.push_slice(&[4.0, 5.0]), 2);
    assert_eq!(output.pull(&mut samples), 0);
    assert_eq!(samples, [0.0; 3]);
    state.paused.store(false, Ordering::Release);
    assert_eq!(output.pull(&mut samples), 2);
    assert_eq!(samples, [4.0, 5.0, 0.0]);
}

#[test]
fn old_stream_samples_counted_after_next_epoch_do_not_reach_the_new_stream() {
    let state = Arc::new(AudioState::new());
    let (mut input, mut output) = output::ring_with_state(8, Arc::clone(&state));
    assert_eq!(input.push_slice(&[1.0, 2.0]), 2);
    let mut samples = [0.0; 2];
    assert_eq!(output.pull(&mut samples), 2);

    state.next_epoch();
    // A pull that read the old epoch and finishes after the switch.
    state.consumed.fetch_add(2, Ordering::AcqRel);
    state.underrun.store(true, Ordering::Release);
    let mut one = [0.0; 1];
    assert_eq!(output.pull(&mut []), 0);
    assert!(!state.underrun.load(Ordering::Acquire));

    assert_eq!(input.push_slice(&[3.0]), 1);
    assert_eq!(output.pull(&mut one), 1);
    assert_eq!(state.consumed.load(Ordering::Acquire), 1);
}
