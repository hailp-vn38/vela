use super::*;

#[test]
fn secret_types_redact_debug_output() {
    let value = SecretValue::new("sk-test-value".to_owned());
    let reference = SecretRef::parse("VOICE_PROVIDER_LLM_ABC_API_KEY".to_owned()).unwrap();
    let string = SecretString::new("sk-test-value");
    assert_eq!(format!("{value:?}"), "SecretValue([REDACTED])");
    assert_eq!(format!("{reference:?}"), "SecretRef([REDACTED])");
    assert_eq!(format!("{string:?}"), "[REDACTED]");
}

#[test]
fn secret_ref_parse_rejects_malformed_names() {
    assert_eq!(
        SecretRef::parse(String::new()).err(),
        Some(SecretRefError::Length)
    );
    assert_eq!(
        SecretRef::parse("x".repeat(257)).err(),
        Some(SecretRefError::Length)
    );
    assert_eq!(
        SecretRef::parse("A\tB".to_owned()).err(),
        Some(SecretRefError::Character)
    );
    assert_eq!(
        SecretRef::parse(" KEY".to_owned()).err(),
        Some(SecretRefError::Whitespace)
    );
    assert!(SecretRef::parse(format!("sealed:{}", "x".repeat(300))).is_ok());
}

#[test]
fn env_resolver_rejects_lowercase_names_and_reports_missing_variables() {
    let lowercase = SecretRef::parse("lowercase_name".to_owned()).unwrap();
    assert_eq!(
        EnvSecretResolver.resolve(&lowercase).err(),
        Some(SecretResolveError::Invalid)
    );
    let missing = SecretRef::parse("VELA_SECRETS_TEST_MISSING_NAME".to_owned()).unwrap();
    assert_eq!(
        EnvSecretResolver.resolve(&missing).err(),
        Some(SecretResolveError::Unavailable)
    );
}

#[test]
fn mcp_credentials_are_derived_only_for_authenticated_servers() {
    assert_eq!(
        mcp_secret_env("weather", "bearer").as_deref(),
        Some("VOICE_MCP_WEATHER_TOKEN")
    );
    assert_eq!(
        mcp_secret_env("home_automation", "header").as_deref(),
        Some("VOICE_MCP_HOME_AUTOMATION_TOKEN")
    );
    assert!(mcp_secret_env("weather", "none").is_none());
    assert!(mcp_secret_env("foo-bar", "bearer").is_none());
}
