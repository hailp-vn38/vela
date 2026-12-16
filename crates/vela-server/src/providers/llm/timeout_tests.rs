use std::time::Duration;

use super::{CustomLimits, TimeoutProfile, resolve, valid_timeout_bounds};

#[test]
fn profile_resolve_legacy_larger_than_default_raises_max_total() {
    let limits = resolve(
        Some(TimeoutProfile::Standard),
        CustomLimits::default(),
        900_000,
    );
    assert_eq!(limits.first_byte, Duration::from_secs(120));
    assert_eq!(limits.idle, Duration::from_secs(90));
    assert_eq!(limits.max_total, Duration::from_secs(900));
}

#[test]
fn profile_resolve_custom_and_validation() {
    let custom = CustomLimits {
        first_byte_ms: Some(45_000),
        idle_ms: Some(30_000),
        max_total_ms: Some(300_000),
    };
    assert!(valid_timeout_bounds(
        Some(TimeoutProfile::Custom),
        custom,
        60_000
    ));
    let limits = resolve(Some(TimeoutProfile::Custom), custom, 60_000);
    assert_eq!(limits.first_byte, Duration::from_secs(45));
    assert_eq!(limits.idle, Duration::from_secs(30));
    assert_eq!(limits.max_total, Duration::from_secs(300));

    // idle > max_total is rejected
    assert!(!valid_timeout_bounds(
        Some(TimeoutProfile::Custom),
        CustomLimits {
            first_byte_ms: Some(30_000),
            idle_ms: Some(120_000),
            max_total_ms: Some(60_000),
        },
        60_000,
    ));
}
