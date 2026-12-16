//! Redacted runtime secret interface; stored credentials are authenticated encrypted snapshots.
use zeroize::Zeroizing;

#[derive(PartialEq, Eq)]
pub struct SecretRef(String);
impl SecretRef {
    pub fn parse(value: String) -> Result<Self, SecretRefError> {
        let bytes = value.as_bytes();
        if bytes.is_empty()
            || bytes.len()
                > if value.starts_with("sealed:") {
                    98_304
                } else {
                    256
                }
        {
            return Err(SecretRefError::Length);
        }
        if bytes.iter().any(|b| !(0x20..=0x7e).contains(b)) {
            return Err(SecretRefError::Character);
        }
        if bytes.iter().all(|b| *b == b' ')
            || bytes.first() == Some(&b' ')
            || bytes.last() == Some(&b' ')
        {
            return Err(SecretRefError::Whitespace);
        }
        Ok(Self(value))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl std::fmt::Debug for SecretRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretRef([REDACTED])")
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretRefError {
    Length,
    Character,
    Whitespace,
}
/// Environment names are derived exclusively from immutable resource identities.
/// No Admin mutation or database column chooses where secrets are read from.
pub fn env_key(key: &str) -> Option<String> {
    if key.is_empty()
        || !key
            .bytes()
            .all(|byte| byte == b'_' || byte.is_ascii_lowercase() || byte.is_ascii_digit())
    {
        return None;
    }
    Some(key.to_ascii_uppercase())
}

/// Fallback environment credential for authenticated MCP servers.
pub fn mcp_secret_env(key: &str, auth_type: &str) -> Option<String> {
    if !matches!(auth_type, "bearer" | "header") {
        return None;
    }
    Some(format!("VOICE_MCP_{}_TOKEN", env_key(key)?))
}

/// Fallback environment credential for outbound notification channels.
pub fn notification_channel_secret_env(channel: &str) -> Option<&'static str> {
    match channel {
        "telegram" => Some("VOICE_NOTIFICATION_TELEGRAM_BOT_TOKEN"),
        "zalo" => Some("VOICE_NOTIFICATION_ZALO_BOT_TOKEN"),
        _ => None,
    }
}

pub struct SecretValue(Zeroizing<String>);
impl SecretValue {
    pub fn new(value: String) -> Self {
        Self(Zeroizing::new(value))
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
}
impl<'de> serde::Deserialize<'de> for SecretValue {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(Self::new)
    }
}
impl std::fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretValue([REDACTED])")
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretResolveError {
    Invalid,
    Unavailable,
}
pub trait SecretResolver: Send + Sync {
    fn resolve(&self, reference: &SecretRef) -> Result<SecretValue, SecretResolveError>;
    fn seal(&self, _value: &SecretValue, _scope: &str) -> Result<String, SecretResolveError> {
        Err(SecretResolveError::Unavailable)
    }
}

/// Resolves encrypted snapshots or deployment environment references.
/// Admin requests never accept caller-chosen references.
#[derive(Default)]
pub struct EnvSecretResolver;

impl SecretResolver for EnvSecretResolver {
    fn seal(&self, value: &SecretValue, scope: &str) -> Result<String, SecretResolveError> {
        crate::credentials::CredentialCipher::from_environment()?.seal(value, scope)
    }
    fn resolve(&self, reference: &SecretRef) -> Result<SecretValue, SecretResolveError> {
        let name = reference.as_str();
        if name.starts_with("sealed:") {
            return crate::credentials::CredentialCipher::from_environment()?.resolve(reference);
        }
        if !name
            .bytes()
            .all(|byte| byte == b'_' || byte.is_ascii_uppercase() || byte.is_ascii_digit())
        {
            return Err(SecretResolveError::Invalid);
        }
        std::env::var(name)
            .map(SecretValue::new)
            .map_err(|_| SecretResolveError::Unavailable)
    }
}

/// Credential string whose `Debug` output is redacted.
#[derive(Clone, Default, serde::Deserialize)]
pub struct SecretString(String);

#[allow(dead_code)]
impl SecretString {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for SecretString {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("[REDACTED]")
    }
}

#[cfg(test)]
#[path = "secrets_tests.rs"]
mod tests;
