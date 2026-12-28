use std::time::{Duration, Instant};

use music::{MusicCommand, MusicEvent, PlayFailure, PlaybackClock, TrackId};

#[test]
fn player_protocol_types_are_available_without_runtime_audio() {
    let command = MusicCommand::Play {
        generation: 7,
        track: TrackId::from("track"),
        at: Duration::from_secs(3),
    };
    let event = MusicEvent::Failed {
        generation: 7,
        reason: PlayFailure::NoOutput,
    };
    let clock = PlaybackClock {
        generation: 7,
        position: Duration::from_secs(3),
        at: Instant::now(),
        playing: false,
    };

    assert!(matches!(command, MusicCommand::Play { generation: 7, .. }));
    assert!(matches!(
        event,
        MusicEvent::Failed {
            generation: 7,
            reason: PlayFailure::NoOutput
        }
    ));
    assert_eq!(clock.position, Duration::from_secs(3));
}

#[cfg(feature = "player")]
#[test]
fn mixer_can_create_and_use_the_public_pcm_ring() {
    let (mut input, mut output) = music::pcm::ring(4);
    assert_eq!(input.push_slice(&[0.25, -0.5]), 2);
    let mut samples = [0.0; 3];
    assert_eq!(output.pull(&mut samples), 2);
    assert_eq!(samples, [0.25, -0.5, 0.0]);
}
