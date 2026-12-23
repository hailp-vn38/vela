use super::*;

const FLOW_TOML: &str = r#"
id = "example-forum"
title = "Example forum"
allowed_hosts = ["forum.example.com"]
timezone = "Asia/Ho_Chi_Minh"

[auth]
kind = "captured_cookies"
login_url = "https://forum.example.com/login?next=%2Fnews"

[auth.verify]
url = "https://forum.example.com/me"
not_redirect_to = "/login"

[crawl]
seeds = ["https://forum.example.com/c/news"]
scope = { url_prefix = "https://forum.example.com/c/news" }
exclude = ["*/private/*"]
max_pages = 200
max_depth = 3
min_host_delay_ms = 2000
render = "when_empty"
content_selector = "article"
"#;

#[test]
fn valid_flow_creates_crawl_spec_with_default_excludes_and_auth_patterns() {
    let flow = CrawlFlow::from_toml(FLOW_TOML).expect("valid flow");
    let spec = flow.to_crawl_spec();

    assert_eq!(spec.seeds[0].as_str(), "https://forum.example.com/c/news");
    assert_eq!(spec.max_pages, 200);
    assert_eq!(spec.max_depth, 3);
    assert_eq!(spec.content_selector.as_deref(), Some("article"));
    assert!(matches!(
        spec.render,
        web_crawl::RenderPolicy::WhenEmpty { .. }
    ));
    assert_eq!(
        spec.scope
            .exclude
            .iter()
            .map(|pattern| pattern.0.as_str())
            .collect::<Vec<_>>(),
        [
            "*/private/*",
            "*/logout*",
            "*/signout*",
            "*/delete*",
            "*/settings*",
            "*/account*"
        ]
    );
    assert_eq!(
        spec.auth_check
            .login_urls
            .iter()
            .map(|pattern| pattern.0.as_str())
            .collect::<Vec<_>>(),
        ["https://forum.example.com/login*", "*/login*"]
    );
}

#[test]
fn valid_flow_deserializes_from_json() {
    let flow = CrawlFlow::from_toml(FLOW_TOML).expect("valid TOML");
    let json = serde_json::to_string(&flow).expect("serialize flow");
    let round_trip = CrawlFlow::from_json(&json).expect("valid JSON");

    assert_eq!(round_trip.id, "example-forum");
    assert_eq!(
        round_trip.to_crawl_spec().content_selector.as_deref(),
        Some("article")
    );
}

#[test]
fn flow_validation_rejects_invalid_identity_hosts_limits_render_and_schedule() {
    let cases = [
        (
            FLOW_TOML.replace("id = \"example-forum\"", "id = \"Example Forum\""),
            "id",
        ),
        (
            FLOW_TOML.replace("max_pages = 200", "max_pages = 1001"),
            "crawl.max_pages",
        ),
        (
            FLOW_TOML.replace("max_depth = 3", "max_depth = 6"),
            "crawl.max_depth",
        ),
        (
            FLOW_TOML.replace("min_host_delay_ms = 2000", "min_host_delay_ms = 999"),
            "crawl.min_host_delay_ms",
        ),
        (
            FLOW_TOML.replace(
                "timezone = \"Asia/Ho_Chi_Minh\"",
                "timezone = \"Mars/Olympus\"",
            ),
            "timezone",
        ),
        (
            FLOW_TOML.replace(
                "timezone = \"Asia/Ho_Chi_Minh\"",
                "timezone = \"Asia/Ho_Chi_Minh\"\nschedule = \"not cron\"",
            ),
            "schedule",
        ),
    ];
    for (document, field) in cases {
        let error = CrawlFlow::from_toml(&document).expect_err("invalid field must be rejected");
        assert_eq!(validation_field(error), field);
    }

    for schedule in ["0 7 * * *", "0 0 7 * * *", "0 7 * * 0"] {
        let document = FLOW_TOML.replace(
            "timezone = \"Asia/Ho_Chi_Minh\"",
            &format!("timezone = \"Asia/Ho_Chi_Minh\"\nschedule = \"{schedule}\""),
        );
        assert!(CrawlFlow::from_toml(&document).is_ok(), "{schedule}");
    }
}

#[test]
fn flow_validation_rejects_hosts_outside_the_allowlist() {
    for (document, field) in [
        (
            FLOW_TOML.replace(
                "allowed_hosts = [\"forum.example.com\"]",
                "allowed_hosts = [\"forum.example.com:443\"]",
            ),
            "allowed_hosts",
        ),
        (
            FLOW_TOML.replace(
                "https://forum.example.com/c/news\"]",
                "https://other.example.com/c/news\"]",
            ),
            "crawl.seeds",
        ),
        (
            FLOW_TOML.replace(
                "url_prefix = \"https://forum.example.com/c/news\"",
                "url_prefix = \"https://other.example.com/c/news\"",
            ),
            "crawl.scope.url_prefix",
        ),
        (
            FLOW_TOML.replace(
                "https://forum.example.com/login?next=%2Fnews",
                "https://other.example.com/login",
            ),
            "auth.login_url",
        ),
        (
            FLOW_TOML.replace(
                "https://forum.example.com/me",
                "https://other.example.com/me",
            ),
            "auth.verify.url",
        ),
    ] {
        let error = CrawlFlow::from_toml(&document).expect_err("foreign host must be rejected");
        assert_eq!(validation_field(error), field);
    }
}

#[test]
fn flow_validation_rejects_header_rendering_and_missing_login_detection() {
    let header = FLOW_TOML.replace(
        "kind = \"captured_cookies\"\nlogin_url = \"https://forum.example.com/login?next=%2Fnews\"",
        "kind = \"header\"\nheader = \"Authorization\"",
    );
    let error = CrawlFlow::from_toml(&header).expect_err("header cannot use browser rendering");
    assert_eq!(validation_field(error), "crawl.render");

    let no_login_detection = FLOW_TOML
        .replace(
            "login_url = \"https://forum.example.com/login?next=%2Fnews\"\n",
            "",
        )
        .replace("not_redirect_to = \"/login\"\n", "");
    let error = CrawlFlow::from_toml(&no_login_detection)
        .expect_err("captured cookies must detect a lost login");
    assert_eq!(validation_field(error), "auth.login_url");

    let form = FLOW_TOML
        .replace(
            "kind = \"captured_cookies\"\nlogin_url = \"https://forum.example.com/login?next=%2Fnews\"",
            "kind = \"form\"\nusername_selector = \"#user\"\npassword_selector = \"#pass\"\nsubmit_selector = \"button[type=submit]\"",
        )
        .replace("not_redirect_to = \"/login\"\n", "");
    let error = CrawlFlow::from_toml(&form).expect_err("form auth must detect a lost login");
    assert_eq!(validation_field(error), "auth.login_url");
}

#[test]
fn invalid_toml_does_not_echo_unrecognized_credential_values() {
    let document = FLOW_TOML.replace(
        "title = \"Example forum\"",
        "title = \"Example forum\"\ncredential = \"secret-value\"",
    );
    let error = CrawlFlow::from_toml(&document).expect_err("credential is not a flow field");
    assert!(!error.to_string().contains("secret-value"));
}

#[test]
fn embedded_builtin_flows_validate_and_start_disabled() {
    validate_builtin_flows().expect("all built-in flows validate");
    let builtins = builtin_flows().expect("built-in definitions parse");

    assert_eq!(builtins.len(), 1);
    assert_eq!(builtins[0].flow.id, "rust-lang-home");
    assert!(!builtins[0].enabled);
}

fn validation_field(error: CrawlFlowError) -> &'static str {
    match error {
        CrawlFlowError::Validation(error) => error.field,
        CrawlFlowError::InvalidDocument => panic!("expected a field validation error"),
    }
}

#[test]
fn invalid_css_selectors_are_rejected() {
    let bad_content = FLOW_TOML.replace(
        r#"content_selector = "article""#,
        r#"content_selector = "article[""#,
    );
    assert!(matches!(
        CrawlFlow::from_toml(&bad_content),
        Err(CrawlFlowError::Validation(FlowValidationError {
            field: "crawl.content_selector",
            ..
        }))
    ));

    let bad_verify = FLOW_TOML.replace(
        r#"not_redirect_to = "/login""#,
        "not_redirect_to = \"/login\"\nlogged_in_selector = \"#user[\"",
    );
    assert!(matches!(
        CrawlFlow::from_toml(&bad_verify),
        Err(CrawlFlowError::Validation(FlowValidationError {
            field: "auth.verify.logged_in_selector",
            ..
        }))
    ));
}
