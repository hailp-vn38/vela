use super::*;
use crate::services::provider_runtime::PRESSURE_FLOOR_BYTES;

fn version(revision: i64) -> ProviderVersion {
    ProviderVersion::database(1, revision)
}

const KEY: ResourceKey = ResourceKey([1; 32]);

fn demand(key: Option<&ResourceKey>) -> Demand<'_> {
    Demand {
        key,
        bytes: 10,
        budget_bytes: 25,
        max_resources: 4,
        available_bytes: None,
    }
}

/// One resource of 10 bytes in `state`, used by version 1.
fn registry(state: RuntimeState) -> Registry {
    let mut registry = Registry::default();
    registry.insert_queued(version(1), Some(KEY), 10, Instant::now());
    registry.resources.get_mut(&1).unwrap().state = state;
    registry
}

#[test]
fn a_known_version_is_registered_whatever_its_state() {
    let registry = registry(RuntimeState::Draining);
    assert_eq!(
        registry.place(&version(1), &demand(Some(&KEY))),
        Ok(Placement::Registered)
    );
}

#[test]
fn only_a_usable_or_pending_resource_is_shared() {
    use RuntimeState::*;
    for (state, expected) in [
        (Queued, Placement::Share(1)),
        (Loading, Placement::Share(1)),
        (Ready, Placement::Share(1)),
        (Failed, Placement::Build),
        (Draining, Placement::Build),
        (Quarantined, Placement::Build),
    ] {
        assert_eq!(
            registry(state).place(&version(2), &demand(Some(&KEY))),
            Ok(expected),
            "{state:?}"
        );
    }
    assert_eq!(
        registry(Ready).place(&version(2), &demand(None)),
        Ok(Placement::Build),
        "a version without a key is isolated"
    );
}

#[test]
fn the_budget_separates_never_from_not_now() {
    let registry = registry(RuntimeState::Ready);
    let with = |bytes, max_resources| Demand {
        bytes,
        max_resources,
        ..demand(None)
    };
    assert_eq!(
        registry.place(&version(2), &with(26, 4)),
        Err(RuntimeError::Configuration)
    );
    assert_eq!(
        registry.place(&version(2), &with(16, 4)),
        Err(RuntimeError::MemoryPressure)
    );
    assert_eq!(
        registry.place(&version(2), &with(10, 1)),
        Err(RuntimeError::MemoryPressure)
    );
    assert_eq!(
        registry.place(&version(2), &with(15, 4)),
        Ok(Placement::Build)
    );
}

#[test]
fn free_memory_must_cover_the_floor_and_pending_builds() {
    let with = |available| Demand {
        available_bytes: Some(available),
        ..demand(None)
    };
    let pending = registry(RuntimeState::Loading);
    assert_eq!(
        pending.place(&version(2), &with(PRESSURE_FLOOR_BYTES + 19)),
        Ok(Placement::OsMemoryShort { shortfall: 1 })
    );
    assert_eq!(
        registry(RuntimeState::Ready).place(&version(2), &with(PRESSURE_FLOOR_BYTES + 19)),
        Ok(Placement::Build)
    );
}

#[test]
fn version_room_never_orphans_a_resource() {
    let mut registry = registry(RuntimeState::Ready);
    assert_eq!(registry.make_version_room(1), Err(RuntimeError::Busy));
    registry.attach(version(2), 1, Instant::now());
    assert_eq!(registry.make_version_room(2), Ok(()));
    assert_eq!(registry.users(1).count(), 1);
}
