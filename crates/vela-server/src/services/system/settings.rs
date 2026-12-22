//! System settings at run time (ADR 0173): the stored sections laid over the config at startup,
//! and saves from the Admin web. A live section reaches new sessions and requests at once; the
//! rest take effect at the next start.

use crate::{
    app::AppState,
    config::{
        AppConfig, EnrollmentTransport, SecretString,
        system_settings::{Section, SystemSettings},
    },
    database::{
        credentials,
        secrets::{SecretRef, SecretResolver, SecretValue},
        system_settings::StoredSystemSettings,
        writes::WriteError,
    },
};
use serde_json::{Map, Value, json};
use std::sync::{Arc, RwLock};

const BROKER_SCOPE: &str = "system_settings:device_push_broker";
const CLIENT_SCOPE: &str = "system_settings:device_push_client";

#[derive(Default)]
pub struct SystemSettingsControl {
    /// The config without any stored section. `None` in a state built without startup, which then
    /// treats its own config as the base.
    base: Option<Arc<AppConfig>>,
    /// The row this process started with.
    started: Option<StoredSystemSettings>,
    /// Stored sections this process could not use; it runs with their defaults instead.
    rejected: Vec<Section>,
    /// The running config with saved live sections; `None` until the first such save.
    live: RwLock<Option<Arc<AppConfig>>>,
    saving: tokio::sync::Mutex<()>,
}

/// New Device Push passwords of one save; an absent one keeps what is stored.
#[derive(Default)]
pub(crate) struct NewPasswords {
    pub broker: Option<SecretValue>,
    pub client: Option<SecretValue>,
}

pub(crate) enum SaveError {
    /// The values cannot run; the text says why and holds no secret.
    Invalid(String),
    Write(WriteError),
}

impl From<WriteError> for SaveError {
    fn from(error: WriteError) -> Self {
        Self::Write(error)
    }
}

/// Lays the stored sections over `base`. A section that no longer passes validation is skipped
/// with a warning, so a bad value can always be corrected on the web.
pub(crate) fn load(
    base: AppConfig,
    stored: StoredSystemSettings,
    resolver: &dyn SecretResolver,
) -> (AppConfig, SystemSettingsControl) {
    let base = Arc::new(base);
    let defaults = SystemSettings::from_config(&base);
    let sections = sections(&stored);
    let mut config = AppConfig::clone(&base);
    let mut rejected = Vec::new();
    for section in Section::ALL {
        let Some(value) = sections.get(section.key()) else {
            continue;
        };
        let mut candidate = config.clone();
        if section == Section::DevicePush {
            apply_passwords(&mut candidate, &stored, resolver);
        }
        let applied = defaults
            .with_stored_section(section, value)
            .ok_or_else(|| "unreadable stored value".to_owned())
            .and_then(|settings| {
                settings
                    .checked(section, &candidate)
                    .map_err(|error| error.to_string())
            });
        match applied {
            Ok(applied) => config = applied,
            Err(reason) => {
                tracing::warn!(
                    event = "system_settings_section_rejected",
                    section = section.key(),
                    reason,
                    "A stored System settings section cannot be used; its defaults apply"
                );
                rejected.push(section);
            }
        }
    }
    let control = SystemSettingsControl {
        base: Some(base),
        started: Some(stored),
        rejected,
        ..Default::default()
    };
    (config, control)
}

fn sections(stored: &StoredSystemSettings) -> Map<String, Value> {
    serde_json::from_str(&stored.settings_json).unwrap_or_default()
}

/// The full settings a row describes. A section that cannot be read shows its defaults.
fn describe(base: &AppConfig, stored: &StoredSystemSettings) -> SystemSettings {
    let sections = sections(stored);
    Section::ALL
        .into_iter()
        .fold(SystemSettings::from_config(base), |settings, section| {
            sections
                .get(section.key())
                .and_then(|value| settings.with_stored_section(section, value))
                .unwrap_or(settings)
        })
}

/// A password from the environment stays; otherwise the stored one is opened.
fn apply_passwords(
    config: &mut AppConfig,
    stored: &StoredSystemSettings,
    resolver: &dyn SecretResolver,
) {
    let open = |scope: &str, record: &Option<String>| {
        let reference = credentials::reference(scope, record.as_deref(), None)?;
        let value = resolver.resolve(&SecretRef::parse(reference).ok()?).ok()?;
        Some(SecretString::new(value.expose()))
    };
    let push = &mut config.device_push;
    for (password, scope, record) in [
        (
            &mut push.broker_password,
            BROKER_SCOPE,
            &stored.broker_credential,
        ),
        (
            &mut push.client_password,
            CLIENT_SCOPE,
            &stored.client_credential,
        ),
    ] {
        if password.expose().is_empty()
            && let Some(value) = open(scope, record)
        {
            *password = value;
        }
    }
}

impl SystemSettingsControl {
    /// The config new sessions and requests use.
    pub(crate) fn live_config(&self, running: &Arc<AppConfig>) -> Arc<AppConfig> {
        self.live
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .unwrap_or_else(|| Arc::clone(running))
    }

    /// Everything the settings page shows. Passwords appear only as set or not.
    pub(crate) fn view(&self, running: &Arc<AppConfig>, stored: &StoredSystemSettings) -> Value {
        let base = self.base.as_ref().unwrap_or(running);
        let settings = describe(base, stored);
        let restart: Vec<Section> = match &self.started {
            None => Vec::new(),
            Some(started) => {
                let before = describe(base, started);
                Section::ALL
                    .into_iter()
                    .filter(|section| !section.is_live())
                    .filter(|section| {
                        settings.section(*section) != before.section(*section)
                            || *section == Section::DevicePush
                                && (stored.broker_credential != started.broker_credential
                                    || stored.client_credential != started.client_credential)
                    })
                    .collect()
            }
        };
        let password = |from_config: &SecretString, record: &Option<String>| {
            let from_environment = !from_config.expose().is_empty();
            json!({
                "set": from_environment || record.is_some(),
                "from_environment": from_environment,
            })
        };
        json!({
            "revision": stored.revision,
            "settings": settings,
            "broker_password": password(&base.device_push.broker_password, &stored.broker_credential),
            "client_password": password(&base.device_push.client_password, &stored.client_credential),
            "restart_sections": restart,
            "rejected_sections": self.rejected,
        })
    }

    /// Checks and stores one section, then publishes it when it is live.
    pub(crate) async fn save(
        &self,
        state: &AppState,
        section: Section,
        value: Value,
        passwords: NewPasswords,
        expected: i64,
        request: &str,
    ) -> Result<StoredSystemSettings, SaveError> {
        let database = state.database.as_ref().ok_or(WriteError::Unavailable)?;
        let _saving = self.saving.lock().await;
        let mut stored = database
            .system_settings()
            .await
            .map_err(|_| WriteError::Unavailable)?;
        stored.revision = expected;
        for (password, scope, record) in [
            (
                passwords.broker,
                BROKER_SCOPE,
                &mut stored.broker_credential,
            ),
            (
                passwords.client,
                CLIENT_SCOPE,
                &mut stored.client_credential,
            ),
        ] {
            if let Some(password) = password {
                if !credentials::valid_input(&password) {
                    return Err(WriteError::Invalid("credential_invalid").into());
                }
                *record =
                    Some(state.secret_resolver.seal(&password, scope).map_err(|_| {
                        WriteError::UnavailableCode("credential_storage_unavailable")
                    })?);
            }
        }

        let base = self.base.as_ref().unwrap_or(&state.config);
        let settings = SystemSettings::from_config(base)
            .with_section(section, value)
            .ok_or(WriteError::Invalid("validation_failed"))?;
        let mut candidate = AppConfig::clone(&self.live_config(&state.config));
        if section == Section::DevicePush {
            candidate.device_push = base.device_push.clone();
            apply_passwords(&mut candidate, &stored, state.secret_resolver.as_ref());
        }
        let candidate = settings
            .checked(section, &candidate)
            .map_err(|error| SaveError::Invalid(error.to_string()))?;
        if section == Section::DeviceEnrollment {
            prepare_enrollment_prompts(state, &candidate).await?;
        }

        let mut all = sections(&stored);
        all.insert(section.key().into(), settings.section(section));
        stored.settings_json = Value::Object(all).to_string();
        stored.revision = database.save_system_settings(&stored, request).await?;
        if section.is_live() {
            *self
                .live
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::new(candidate));
        }
        Ok(stored)
    }
}

/// WebSocket enrollment speaks its code, so it cannot turn on without the prompt assets.
async fn prepare_enrollment_prompts(
    state: &AppState,
    config: &AppConfig,
) -> Result<(), WriteError> {
    let enrollment = &config.database.devices.enrollment;
    if !enrollment.enabled
        || enrollment.transport != EnrollmentTransport::Websocket
        || state.enrollment_runtime.get().is_some()
    {
        return Ok(());
    }
    let runtime = crate::services::device_enrollment::EnrollmentRuntime::prepare(enrollment)
        .await
        .map_err(|_| WriteError::UnavailableCode("enrollment_prompt_unavailable"))?;
    if let Some(runtime) = runtime {
        let _ = state.enrollment_runtime.set(runtime);
    }
    Ok(())
}
