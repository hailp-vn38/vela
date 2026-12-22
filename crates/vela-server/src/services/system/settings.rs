//! System settings at run time (ADR 0173): the stored sections laid over the config at startup,
//! and saves from the Admin web. A live section reaches new sessions and requests at once; the
//! rest take effect at the next start.

use crate::{
    config::{
        AppConfig, EnrollmentTransport, SecretString,
        system_settings::{Section, SystemSettings},
    },
    database::{
        Database, credentials,
        secrets::{SecretRef, SecretResolver, SecretValue},
        system_settings::StoredSystemSettings,
        writes::WriteError,
    },
    services::device_enrollment::EnrollmentRuntime,
};
use serde_json::{Map, Value, json};
use std::sync::{Arc, LazyLock, OnceLock, RwLock};

/// Differs in every process start, so the web can tell a restarted server from the old one.
static BOOT_ID: LazyLock<String> = LazyLock::new(|| uuid::Uuid::new_v4().to_string());

const BROKER_SCOPE: &str = "system_settings:device_push_broker";
const CLIENT_SCOPE: &str = "system_settings:device_push_client";

#[derive(Default)]
pub struct SystemSettingsControl {
    /// The config without any stored section. `None` in a state built without startup, which then
    /// treats its own config as the base.
    base: Option<Arc<AppConfig>>,
    started: RwLock<Started>,
    /// The running config with saved live sections; `None` until the first such save.
    live: RwLock<Option<Arc<AppConfig>>>,
    saving: tokio::sync::Mutex<()>,
}

#[derive(Default)]
struct Started {
    /// The settings this process started with, as a row: a rejected section holds what runs
    /// instead of it.
    row: Option<StoredSystemSettings>,
    /// Stored sections this process could not use, until they are saved again.
    rejected: Vec<Section>,
}

/// New Device Push passwords of one save; an absent one keeps what is stored.
#[derive(Default)]
pub(crate) struct NewPasswords {
    pub broker: Option<SecretValue>,
    pub client: Option<SecretValue>,
}

/// The parts of the server a save checks against and publishes to.
pub(crate) struct SaveContext<'a> {
    /// The config this process runs with.
    pub config: &'a Arc<AppConfig>,
    pub database: Option<&'a Database>,
    pub secret_resolver: &'a dyn SecretResolver,
    pub enrollment_runtime: &'a OnceLock<Arc<EnrollmentRuntime>>,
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
    let control = SystemSettingsControl {
        base: Some(base),
        started: RwLock::new(Started {
            row: Some(stored.clone()),
            rejected: Vec::new(),
        }),
        ..Default::default()
    };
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
            Err(reason) => control.reject(section, &config, &reason),
        }
    }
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
    /// Whether this process started with a stored `section`, rather than with the config's own.
    pub(crate) fn started_with(&self, section: Section) -> bool {
        self.started()
            .row
            .as_ref()
            .is_some_and(|row| sections(row).contains_key(section.key()))
    }

    /// Puts the config's own values of `section` back into `config`, for a stored section that
    /// passed validation but failed to start.
    pub(crate) fn fall_back(&self, section: Section, config: &mut AppConfig, reason: &str) {
        if let Some(base) = &self.base {
            SystemSettings::from_config(base).apply(section, config);
        }
        self.reject(section, config, reason);
    }

    /// Reports a stored section this process cannot use; `running` is what it uses instead.
    pub(crate) fn reject(&self, section: Section, running: &AppConfig, reason: &str) {
        tracing::warn!(
            event = "system_settings_section_rejected",
            section = section.key(),
            reason,
            "A stored System settings section cannot be used as saved"
        );
        let mut started = self
            .started
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(row) = &mut started.row {
            let mut all = sections(row);
            all.insert(
                section.key().into(),
                SystemSettings::from_config(running).section(section),
            );
            row.settings_json = Value::Object(all).to_string();
        }
        started.rejected.push(section);
    }

    fn started(&self) -> std::sync::RwLockReadGuard<'_, Started> {
        self.started
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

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
        let started = self.started();
        let restart: Vec<Section> = match &started.row {
            None => Vec::new(),
            Some(row) => {
                let before = describe(base, row);
                Section::ALL
                    .into_iter()
                    .filter(|section| !section.is_live() && !started.rejected.contains(section))
                    .filter(|section| {
                        settings.section(*section) != before.section(*section)
                            || *section == Section::DevicePush
                                && (stored.broker_credential != row.broker_credential
                                    || stored.client_credential != row.client_credential)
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
            "boot_id": *BOOT_ID,
            "revision": stored.revision,
            "settings": settings,
            "broker_password": password(&base.device_push.broker_password, &stored.broker_credential),
            "client_password": password(&base.device_push.client_password, &stored.client_credential),
            "restart_sections": restart,
            "rejected_sections": started.rejected,
        })
    }

    /// Checks and stores one section, then publishes it when it is live.
    pub(crate) async fn save(
        &self,
        context: SaveContext<'_>,
        section: Section,
        value: Value,
        passwords: NewPasswords,
        expected: i64,
        request: &str,
    ) -> Result<StoredSystemSettings, SaveError> {
        let database = context.database.ok_or(WriteError::Unavailable)?;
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
                *record = Some(
                    context
                        .secret_resolver
                        .seal(&password, scope)
                        .map_err(|_| {
                            WriteError::UnavailableCode("credential_storage_unavailable")
                        })?,
                );
            }
        }

        let base = self.base.as_ref().unwrap_or(context.config);
        let settings = SystemSettings::from_config(base)
            .with_section(section, value)
            .ok_or(WriteError::Invalid("validation_failed"))?;
        let mut candidate = AppConfig::clone(&self.live_config(context.config));
        if section == Section::DevicePush {
            candidate.device_push = base.device_push.clone();
            apply_passwords(&mut candidate, &stored, context.secret_resolver);
        }
        let candidate = settings
            .checked(section, &candidate)
            .map_err(|error| SaveError::Invalid(error.to_string()))?;
        if section == Section::DeviceEnrollment {
            prepare_enrollment_prompts(context.enrollment_runtime, &candidate).await?;
        }

        let mut all = sections(&stored);
        all.insert(section.key().into(), settings.section(section));
        stored.settings_json = Value::Object(all).to_string();
        stored.revision = database.save_system_settings(&stored, request).await?;
        self.started
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .rejected
            .retain(|rejected| *rejected != section);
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
    enrollment_runtime: &OnceLock<Arc<EnrollmentRuntime>>,
    config: &AppConfig,
) -> Result<(), WriteError> {
    let enrollment = &config.database.devices.enrollment;
    if !enrollment.enabled
        || enrollment.transport != EnrollmentTransport::Websocket
        || enrollment_runtime.get().is_some()
    {
        return Ok(());
    }
    let runtime = EnrollmentRuntime::prepare(enrollment)
        .await
        .map_err(|_| WriteError::UnavailableCode("enrollment_prompt_unavailable"))?;
    if let Some(runtime) = runtime {
        let _ = enrollment_runtime.set(runtime);
    }
    Ok(())
}
