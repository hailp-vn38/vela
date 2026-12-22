//! Immutable cold candidates. Preparing acquires exact admitted versions outside the actor.
use super::{ProfileSource, ProfileUnavailable, profile::MAX_TEMPLATE_PROMPT_BYTES};
use crate::{
    config::EffectiveProviderBindings,
    database::{AdmittedAssignment, DesiredProvider},
    providers::{ResolvedAgentRuntimes, RuntimeCatalog},
    services::provider_runtime::{
        ProviderRuntimeManager, ProviderVersion, ResourceLease, RuntimeError,
    },
};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone)]
pub struct ConfiguredTemplateProfile {
    pub(in crate::session) source: ProfileSource,
    pub(in crate::session) language: String,
    pub(in crate::session) system_prompt: String,
    pub(in crate::session) providers: EffectiveProviderBindings,
    snapshots: Vec<Arc<DesiredProvider>>,
}
pub struct PreparedTemplateProfile {
    pub configuration: ConfiguredTemplateProfile,
    pub runtimes: ResolvedAgentRuntimes,
    pub leases: Vec<ResourceLease>,
}
impl ConfiguredTemplateProfile {
    /// Every type comes from a database or Gateway binding; admission has already filled the
    /// types a Template leaves unbound with the stored server defaults (ADR 0171).
    pub fn from_assignment(assignment: &AdmittedAssignment) -> Result<Self, ProfileUnavailable> {
        if !assignment.assignment_enabled
            || !assignment.template_enabled
            || assignment.language.trim().is_empty()
            || assignment.prompt.is_empty()
            || assignment.prompt.len() > MAX_TEMPLATE_PROMPT_BYTES
        {
            return Err(ProfileUnavailable);
        }
        let mut snapshots = BTreeMap::new();
        for binding in &assignment.bindings {
            if snapshots.contains_key(binding.provider_type.as_str()) || !binding.provider_enabled {
                return Err(ProfileUnavailable);
            }
            let snapshot = binding.snapshot.as_ref().ok_or(ProfileUnavailable)?;
            if snapshot.id <= 0
                || snapshot.revision <= 0
                || snapshot.key != binding.provider_key
                || snapshot.kind != binding.provider_type
                || !["vad", "asr", "llm", "tts", "speaker"].contains(&snapshot.kind.as_str())
                || snapshots
                    .insert(snapshot.kind.as_str(), Arc::clone(snapshot))
                    .is_some()
            {
                return Err(ProfileUnavailable);
            }
        }
        let key = |kind: &str| {
            snapshots
                .get(kind)
                .map(|row| row.key.clone())
                .ok_or(ProfileUnavailable)
        };
        let providers = EffectiveProviderBindings {
            vad: key("vad")?,
            asr: key("asr")?,
            llm: key("llm")?,
            tts: key("tts")?,
            speaker: snapshots.get("speaker").map(|row| row.key.clone()),
        };
        Ok(Self {
            source: ProfileSource::Template {
                template_id: assignment.template_id,
                template_key: assignment.template_key.clone(),
                template_name: assignment.template_name.clone(),
                template_revision: assignment.template_revision,
            },
            language: assignment.language.clone(),
            system_prompt: assignment.prompt.clone(),
            providers,
            snapshots: snapshots.into_values().collect(),
        })
    }
    pub fn template_key(&self) -> &str {
        match &self.source {
            ProfileSource::Template { template_key, .. } => template_key,
            ProfileSource::ServerDefault => {
                unreachable!("configured candidates require assignments")
            }
        }
    }
    pub fn provider_versions(&self) -> Vec<ProviderVersion> {
        self.snapshots
            .iter()
            .map(|row| ProviderVersion::of(row))
            .collect()
    }
    /// All four slots use one admission deadline. Failure drops every acquired lease before
    /// returning, leaving the current profile untouched. Only the manager may retain warm cache.
    pub async fn prepare(
        &self,
        manager: &Arc<ProviderRuntimeManager>,
        deadline: tokio::time::Instant,
    ) -> Result<PreparedTemplateProfile, RuntimeError> {
        let (runtimes, leases) =
            acquire_agent_runtimes(manager, &self.snapshots, &self.providers, deadline).await?;
        Ok(PreparedTemplateProfile {
            configuration: self.clone(),
            runtimes,
            leases,
        })
    }
}

/// Acquires every slot of one agent under a shared deadline and resolves `providers` against them.
/// The runtimes stay usable only while the returned leases are held. A failure drops the leases
/// acquired so far.
pub(crate) async fn acquire_agent_runtimes(
    manager: &Arc<ProviderRuntimeManager>,
    snapshots: &[Arc<DesiredProvider>],
    providers: &EffectiveProviderBindings,
    deadline: tokio::time::Instant,
) -> Result<(ResolvedAgentRuntimes, Vec<ResourceLease>), RuntimeError> {
    let mut leases = Vec::with_capacity(snapshots.len());
    let mut catalog = RuntimeCatalog::default();
    for snapshot in snapshots {
        let lease = manager
            .acquire_until(snapshot.as_ref().clone(), deadline)
            .await?;
        log_provider_loaded(snapshot);
        let resident = lease.runtimes().ok_or(RuntimeError::Unavailable)?;
        catalog.vad.extend(resident.vad);
        catalog.asr.extend(resident.asr);
        catalog.llm.extend(resident.llm);
        catalog.tts.extend(resident.tts);
        catalog.speaker.extend(resident.speaker);
        leases.push(lease);
    }
    let runtimes = catalog
        .resolve(providers)
        .map_err(|_| RuntimeError::Unavailable)?;
    Ok((runtimes, leases))
}

/// Names the provider a Voice Session just acquired, by type and configured name.
fn log_provider_loaded(snapshot: &DesiredProvider) {
    tracing::info!(
        provider_kind = %snapshot.kind,
        provider_name = %snapshot.key,
        "voice session loaded provider"
    );
}

impl std::fmt::Debug for ConfiguredTemplateProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfiguredTemplateProfile")
            .field("versions", &self.provider_versions())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::AdmittedProviderBinding;

    fn provider(id: i64, kind: &str) -> Arc<DesiredProvider> {
        Arc::new(DesiredProvider {
            id,
            key: kind.to_owned(),
            kind: kind.to_owned(),
            adapter: "test".into(),
            config_json: "{}".into(),
            secret_ref: None,
            revision: 1,
        })
    }

    fn assignment(kinds: &[&str]) -> AdmittedAssignment {
        AdmittedAssignment {
            template_id: 1,
            template_key: "t".into(),
            template_name: "T".into(),
            language: "en".into(),
            prompt: "hello".into(),
            template_enabled: true,
            template_revision: 1,
            is_default: true,
            assignment_enabled: true,
            bindings: kinds
                .iter()
                .map(|kind| AdmittedProviderBinding {
                    provider_type: (*kind).to_owned(),
                    provider_key: (*kind).to_owned(),
                    provider_enabled: true,
                    snapshot: Some(provider(1, kind)),
                })
                .collect(),
        }
    }

    #[test]
    fn a_speaker_binding_is_admitted_as_an_optional_slot() {
        let assignment = assignment(&["vad", "asr", "llm", "tts", "speaker"]);
        let profile = ConfiguredTemplateProfile::from_assignment(&assignment).unwrap();
        assert_eq!(profile.providers.speaker.as_deref(), Some("speaker"));
    }

    #[test]
    fn an_absent_speaker_slot_is_not_filled_from_a_deployment_default() {
        let assignment = assignment(&["vad", "asr", "llm", "tts"]);
        let profile = ConfiguredTemplateProfile::from_assignment(&assignment).unwrap();
        assert_eq!(profile.providers.speaker, None);
    }

    #[test]
    fn a_speaker_binding_must_match_the_provider_kind() {
        let mut assignment = assignment(&["vad", "asr", "llm", "tts"]);
        assignment.bindings.push(AdmittedProviderBinding {
            provider_type: "speaker".into(),
            provider_key: "vad".into(),
            provider_enabled: true,
            snapshot: Some(provider(9, "vad")),
        });
        assert!(ConfiguredTemplateProfile::from_assignment(&assignment).is_err());
    }
}
