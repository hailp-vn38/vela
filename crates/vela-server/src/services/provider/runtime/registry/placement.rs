//! Where one version gets its resource from. Decides from registry state alone: it takes no permit,
//! reads no clock and starts nothing.
use super::*;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Placement {
    /// The version already points at a resource, whatever its state.
    Registered,
    /// Another version's resource serves the same key.
    Share(ResourceId),
    Build,
    /// Real OS memory cannot hold the new runtime; `shortfall` more bytes must be free.
    OsMemoryShort {
        shortfall: u64,
    },
}

/// What a new resource would need, and what the deployment can give it.
pub(super) struct Demand<'a> {
    pub(super) key: Option<&'a ResourceKey>,
    pub(super) bytes: u64,
    pub(super) budget_bytes: u64,
    pub(super) max_resources: usize,
    /// Free OS memory; `None` when unreadable, which skips that check.
    pub(super) available_bytes: Option<u64>,
}

impl Registry {
    pub(super) fn place(
        &self,
        version: &ProviderVersion,
        demand: &Demand<'_>,
    ) -> Result<Placement, RuntimeError> {
        if self.versions.contains_key(version) {
            return Ok(Placement::Registered);
        }
        if let Some(id) = demand.key.and_then(|key| self.shareable(key)) {
            return Ok(Placement::Share(id));
        }
        if demand.bytes > demand.budget_bytes {
            return Err(RuntimeError::Configuration);
        }
        if self.reserved_resources() >= demand.max_resources
            || demand.bytes > demand.budget_bytes.saturating_sub(self.reserved_bytes())
        {
            return Err(RuntimeError::MemoryPressure);
        }
        // Pending builds may already occupy part of `available_bytes`; counting them again is
        // deliberately conservative.
        let shortfall = demand.available_bytes.map_or(0, |available| {
            demand
                .bytes
                .saturating_add(super::super::memory::PRESSURE_FLOOR_BYTES)
                .saturating_add(self.bytes_in(&[RuntimeState::Queued, RuntimeState::Loading]))
                .saturating_sub(available)
        });
        if shortfall > 0 {
            return Ok(Placement::OsMemoryShort { shortfall });
        }
        Ok(Placement::Build)
    }

    fn shareable(&self, key: &ResourceKey) -> Option<ResourceId> {
        self.resources
            .iter()
            .find(|(_, resource)| {
                resource.key.as_ref() == Some(key)
                    && matches!(
                        resource.state,
                        RuntimeState::Queued | RuntimeState::Loading | RuntimeState::Ready
                    )
                    && resource.healthy()
            })
            .map(|(id, _)| *id)
    }

    /// Makes room for one more version by forgetting the longest-unused one whose resource stays
    /// referenced by another version. Forgetting it unloads nothing.
    pub(super) fn make_version_room(&mut self, max_versions: usize) -> Result<(), RuntimeError> {
        if self.versions.len() < max_versions {
            return Ok(());
        }
        let oldest = self
            .versions
            .iter()
            .filter(|(_, version)| version.unused() && self.users(version.resource).count() > 1)
            .min_by_key(|(_, version)| version.idle_since)
            .map(|(version, _)| version.clone());
        if let Some(oldest) = oldest {
            self.versions.remove(&oldest);
        }
        if self.versions.len() < max_versions {
            Ok(())
        } else {
            Err(RuntimeError::Busy)
        }
    }

    /// Capacities already in use cannot change width while their holders run.
    pub(super) fn check_widths(
        &self,
        identity: &super::super::ProviderIdentity,
        logical: usize,
        kind: &str,
        global: Option<usize>,
    ) -> Result<(), RuntimeError> {
        let differs = |quota: Option<&(usize, ProviderRuntimeAdmission)>, width: usize| {
            quota.is_some_and(|(existing, _)| *existing != width)
        };
        if differs(self.quotas.get(identity), logical)
            || global.is_some_and(|width| differs(self.global_quotas.get(kind), width))
        {
            return Err(RuntimeError::Configuration);
        }
        Ok(())
    }

    /// The logical quota of an identity, composed with the quota its whole kind shares.
    pub(super) fn quota(
        &mut self,
        identity: &super::super::ProviderIdentity,
        logical: usize,
        kind: &str,
        global: Option<usize>,
    ) -> ProviderRuntimeAdmission {
        let quota = self
            .quotas
            .entry(identity.clone())
            .or_insert_with(|| (logical, ProviderRuntimeAdmission::new(logical, 1)))
            .1
            .clone();
        let Some(width) = global else {
            return quota;
        };
        let (_, shared) = self
            .global_quotas
            .entry(kind.to_owned())
            .or_insert_with(|| (width, ProviderRuntimeAdmission::new(width, 1)));
        quota.composed(shared)
    }
}

#[cfg(test)]
#[path = "placement_tests.rs"]
mod tests;
