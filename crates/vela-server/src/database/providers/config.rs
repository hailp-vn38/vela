//! Credential-free, bounded provider desired-configuration validation.
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX_PROVIDER_CONFIG_BYTES: usize = 64 * 1024;
const MAX_DEPTH: u8 = 16;
const MAX_NODES: u16 = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderConfigError {
    Invalid,
}

pub fn validate(adapter: &str, value: &Value) -> Result<String, ProviderConfigError> {
    let raw = serde_json::to_string(value).map_err(|_| ProviderConfigError::Invalid)?;
    validate_raw(adapter, &raw)
}

/// This is the startup seam: raw persisted text is bounded before parsing or allocating its tree.
pub fn validate_raw(adapter: &str, raw: &str) -> Result<String, ProviderConfigError> {
    if raw.len() > MAX_PROVIDER_CONFIG_BYTES {
        return Err(ProviderConfigError::Invalid);
    }
    let value: Value = serde_json::from_str(raw).map_err(|_| ProviderConfigError::Invalid)?;
    if !shape(&value, 0, &mut 0) || protected(&value) {
        return Err(ProviderConfigError::Invalid);
    }
    let registry = crate::providers::compiled_provider_adapter_registry();
    if registry.registration(adapter).is_some() {
        registry.validate_config(adapter, &value)
    } else {
        crate::providers::speaker::validate_config(adapter, &value)
    }
}
pub(crate) fn canonical<T, F>(value: &Value, valid: F) -> Result<String, ProviderConfigError>
where
    T: for<'de> Deserialize<'de> + Serialize,
    F: FnOnce(&T) -> bool,
{
    let typed: T =
        serde_json::from_value(value.clone()).map_err(|_| ProviderConfigError::Invalid)?;
    if !valid(&typed) {
        return Err(ProviderConfigError::Invalid);
    }
    serde_json::to_string(&typed).map_err(|_| ProviderConfigError::Invalid)
}
fn shape(value: &Value, depth: u8, nodes: &mut u16) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    match value {
        Value::Object(values) => values.iter().all(|(_, v)| {
            *nodes = nodes.saturating_add(1);
            *nodes <= MAX_NODES && shape(v, depth + 1, nodes)
        }),
        Value::Array(values) => values.iter().all(|v| {
            *nodes = nodes.saturating_add(1);
            *nodes <= MAX_NODES && shape(v, depth + 1, nodes)
        }),
        _ => true,
    }
}
fn protected(value: &Value) -> bool {
    const DENY: &[&str] = &[
        "apikey",
        "token",
        "accesstoken",
        "refreshtoken",
        "bearertoken",
        "password",
        "passwd",
        "secret",
        "clientsecret",
        "authorization",
        "proxyauthorization",
        "credential",
        "credentials",
        "privatekey",
        "secretref",
    ];
    match value {
        Value::Object(values) => values.iter().any(|(key, value)| {
            let normalized: String = key
                .bytes()
                .filter(|b| !matches!(b, b'_' | b'-' | b' ' | b'\t' | b'\r' | b'\n'))
                .map(|b| b.to_ascii_lowercase() as char)
                .collect();
            DENY.contains(&normalized.as_str()) || protected(value)
        }),
        Value::Array(values) => values.iter().any(protected),
        _ => false,
    }
}
