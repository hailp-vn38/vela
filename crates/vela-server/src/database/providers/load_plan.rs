//! Startup partition of database providers into required, optional and unbound sets.
//!
//! The plan is derived from the persisted Device → Agent → Template → Provider graph plus the
//! server provider defaults stored in the database.  It never consults `AppConfig::effective_agent`,
//! because a per-deployment agent override is not evidence that a database provider is needed.

use std::collections::BTreeSet;

use crate::database::{Database, DatabaseError};

/// How startup must treat one database provider instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderLoadRequirement {
    /// Referenced by a server provider default or an enabled Agent default Template.  A
    /// configuration, secret or runtime failure blocks startup before the listener binds.
    Required,
    /// Referenced only by an enabled non-default Template assignment.  A failure leaves the
    /// runtime unavailable and excludes that candidate without blocking boot.
    Optional,
    /// Not referenced by any enabled assignment.  Configuration is still validated so Admin
    /// inspection is honest, but no secret is resolved and no runtime is built.
    Unbound,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderLoadPlan {
    required: BTreeSet<String>,
    optional: BTreeSet<String>,
}

impl ProviderLoadPlan {
    /// Builds a plan from two provider-key sets.  A key reachable through both is loaded once,
    /// as required, so one provider is never materialized twice.
    pub fn new(
        required: impl IntoIterator<Item = String>,
        optional: impl IntoIterator<Item = String>,
    ) -> Self {
        let mut plan = Self {
            required: required.into_iter().collect(),
            optional: optional.into_iter().collect(),
        };
        plan.optional.retain(|key| !plan.required.contains(key));
        plan
    }

    pub fn requirement(&self, key: &str) -> ProviderLoadRequirement {
        if self.required.contains(key) {
            ProviderLoadRequirement::Required
        } else if self.optional.contains(key) {
            ProviderLoadRequirement::Optional
        } else {
            ProviderLoadRequirement::Unbound
        }
    }

    pub fn is_required(&self, key: &str) -> bool {
        self.requirement(key) == ProviderLoadRequirement::Required
    }

    pub fn required_keys(&self) -> &BTreeSet<String> {
        &self.required
    }

    pub fn optional_keys(&self) -> &BTreeSet<String> {
        &self.optional
    }
}

impl Database {
    /// Reads the persisted graph once, before any runtime is constructed.  Two unions are enough:
    /// a provider referenced by an enabled Agent default Template is required, and one reachable
    /// only through enabled non-default assignments is an optional switch candidate.
    pub async fn provider_load_plan(&self) -> Result<ProviderLoadPlan, DatabaseError> {
        let referenced = sqlx::query_as::<_, (String, i64)>(
            "SELECT DISTINCT p.key, ata.is_default \
             FROM template_provider_bindings b \
             JOIN providers p ON b.provider_source='database' AND p.id = b.provider_id \
             JOIN agent_templates t ON t.id = b.template_id \
             JOIN agent_template_assignments ata ON ata.template_id = t.id \
             JOIN agents a ON a.id = ata.agent_id \
             WHERE p.enabled = 1 AND t.enabled = 1 AND ata.enabled = 1 AND a.enabled = 1 \
             UNION SELECT p.key, 1 FROM server_provider_defaults d \
             JOIN providers p ON d.provider_source='database' AND p.id = d.provider_id \
             WHERE p.enabled = 1",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(crate::database::map_sqlx_error)?;

        let mut required = Vec::new();
        let mut optional = Vec::new();
        for (key, is_default) in referenced {
            if is_default == 1 {
                required.push(key);
            } else {
                optional.push(key);
            }
        }
        Ok(ProviderLoadPlan::new(required, optional))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_both_required_and_optional_is_required() {
        let plan =
            ProviderLoadPlan::new(["primary".to_owned()], ["primary".into(), "spare".into()]);
        assert_eq!(
            plan.requirement("primary"),
            ProviderLoadRequirement::Required
        );
        assert_eq!(plan.requirement("spare"), ProviderLoadRequirement::Optional);
        assert_eq!(
            plan.requirement("unbound"),
            ProviderLoadRequirement::Unbound
        );
    }
}
