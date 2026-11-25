use std::collections::BTreeMap;

use serde_json::json;

use crate::{
    browser::{
        BrowserError, BrowserRole, BrowserRuntimeConfig, PageLoad, WaitUntil,
        testing::{FakeBrowser, FakeCall},
    },
    providers::llm::gateway::muse::{config::parse_accounts, pool::UpstreamFailureKind},
    services::llm_gateway::vendors::{OAuthVendorDriver, muse::MuseOAuthDriver},
};

use super::extract_wss_via_browser;

#[tokio::test]
async fn muse_browser_bootstrap_extracts_wss_email_and_refreshed_cookie() {
    let browser = FakeBrowser::new();
    browser.set_navigate_result(Ok(PageLoad {
        http_status: Some(200),
        final_url: "https://muse.ai/thread/new".into(),
    }));
    browser.set_evaluate_json_result(Ok(json!({
        "vmId": "vm-test",
        "authToken": "auth-secret",
        "notaryToken": "notary-secret",
        "email": "person@example.test"
    })));
    browser.set_cookies_result(Ok(vec![crate::browser::BrowserCookie {
        name: "hatch_sess".into(),
        value: crate::config::SecretString::new("new-session"),
        domain: ".muse.ai".into(),
        path: "/".into(),
        expires: None,
        secure: true,
        http_only: true,
        same_site: None,
    }]));
    let cookies = BTreeMap::from([
        ("hatch_sess".to_owned(), "old-session".to_owned()),
        ("theme".to_owned(), "dark".to_owned()),
    ]);

    let session = extract_wss_via_browser(&browser, &cookies)
        .await
        .expect("browser bootstrap succeeds");

    assert!(
        session
            .wss_url
            .starts_with("wss://hatch.metaaivm.com/v1/noise?")
    );
    assert!(session.wss_url.contains("vm_id=vm-test"));
    assert!(session.wss_url.contains("auth_token=auth-secret"));
    assert_eq!(session.vm_id.as_deref(), Some("vm-test"));
    assert_eq!(
        session.discovered_email.as_deref(),
        Some("person@example.test")
    );
    assert_eq!(session.cookie_header, "hatch_sess=new-session");
    let calls = browser.calls();
    assert!(calls.contains(&FakeCall::OpenSession {
        role: BrowserRole::Trusted,
        cookie_count: 2,
        block_resources: vec![],
        allowed_hosts: vec![],
    }));
    assert!(calls.contains(&FakeCall::Navigate {
        url: "https://muse.ai/thread/new".into(),
        wait: WaitUntil::Load,
        timeout: std::time::Duration::from_secs(20),
    }));
    assert_eq!(calls.last(), Some(&FakeCall::Close));
}

#[tokio::test]
async fn muse_browser_bootstrap_maps_unauthorized_to_auth_invalid_and_closes() {
    let browser = FakeBrowser::new();
    browser.set_evaluate_json_result(Ok(serde_json::json!({ "unauthorized": true })));

    let result = extract_wss_via_browser(&browser, &muse_cookies()).await;

    assert!(matches!(result, Err((UpstreamFailureKind::AuthInvalid, _))));
    assert_eq!(browser.calls().last(), Some(&FakeCall::Close));
}

#[tokio::test]
async fn muse_browser_bootstrap_rejects_missing_vm_id_and_auth_token_and_closes() {
    for (value, expected_message) in [
        (serde_json::json!({ "authToken": "token" }), "missing vmId"),
        (
            serde_json::json!({ "vmId": "vm-test" }),
            "missing authToken",
        ),
    ] {
        let browser = FakeBrowser::new();
        browser.set_evaluate_json_result(Ok(value));

        let (kind, message) = error(
            extract_wss_via_browser(&browser, &muse_cookies()).await,
            "required bootstrap fields are present",
        );

        assert_eq!(kind, UpstreamFailureKind::Transient);
        assert!(message.contains(expected_message));
        assert_eq!(browser.calls().last(), Some(&FakeCall::Close));
    }
}

#[tokio::test]
async fn muse_browser_bootstrap_keeps_old_cookies_without_refreshed_hatch_sess() {
    let browser = FakeBrowser::new();
    browser.set_evaluate_json_result(Ok(serde_json::json!({
        "vmId": "vm-test",
        "authToken": "auth-secret"
    })));
    browser.set_cookies_result(Ok(vec![crate::browser::BrowserCookie {
        name: "theme".into(),
        value: crate::config::SecretString::new("light"),
        domain: ".muse.ai".into(),
        path: "/".into(),
        expires: None,
        secure: true,
        http_only: true,
        same_site: None,
    }]));

    let session = extract_wss_via_browser(&browser, &muse_cookies())
        .await
        .expect("browser bootstrap succeeds");

    assert_eq!(session.cookie_header, "hatch_sess=old-session; theme=dark");
    assert_eq!(browser.calls().last(), Some(&FakeCall::Close));
}

#[tokio::test]
async fn muse_browser_bootstrap_closes_session_when_navigation_or_evaluation_fails() {
    let navigation_browser = FakeBrowser::new();
    navigation_browser.set_navigate_result(Err(BrowserError::Protocol(
        "auth-secret must not be surfaced".into(),
    )));
    let (kind, message) = error(
        extract_wss_via_browser(&navigation_browser, &muse_cookies()).await,
        "navigation failure is returned",
    );
    assert_eq!(kind, UpstreamFailureKind::Transient);
    assert!(!message.contains("auth-secret"));
    assert_eq!(navigation_browser.calls().last(), Some(&FakeCall::Close));

    let evaluation_browser = FakeBrowser::new();
    evaluation_browser.set_evaluate_json_result(Err(BrowserError::JsException(
        "auth-secret must not be surfaced".into(),
    )));
    let (kind, message) = error(
        extract_wss_via_browser(&evaluation_browser, &muse_cookies()).await,
        "evaluation failure is returned",
    );
    assert_eq!(kind, UpstreamFailureKind::Transient);
    assert!(!message.contains("auth-secret"));
    assert_eq!(evaluation_browser.calls().last(), Some(&FakeCall::Close));
}

#[tokio::test]
async fn muse_browser_bootstrap_unconfigured_trusted_role_keeps_cookie_import_available() {
    let (browser, _) = crate::browser::local_runtime(BrowserRuntimeConfig::default());
    let (kind, message) = error(
        extract_wss_via_browser(browser.as_ref(), &muse_cookies()).await,
        "Trusted role is unconfigured",
    );
    assert_eq!(kind, UpstreamFailureKind::Transient);
    assert!(message.contains("unavailable"));

    let driver = MuseOAuthDriver::new_with_options(
        reqwest::Client::new(),
        "http://127.0.0.1:1/api/session".into(),
        "http://127.0.0.1:1/api/hatch/vm/wake".into(),
        false,
        browser,
    );
    let imported = driver
        .import_cookie_session(
            "hatch_sess=old-session; hatch_gw=gw-cookie; hatch_vml=vml-cookie; hatch_native_auth_device=device-cookie",
        )
        .await
        .expect("cookie import remains available without the Trusted browser role");
    let accounts = parse_accounts(&imported.bundle.access_token);
    assert_eq!(accounts.len(), 1);
    assert_eq!(
        accounts[0].cookies,
        std::collections::BTreeMap::from([
            ("hatch_gw".to_owned(), "gw-cookie".to_owned()),
            (
                "hatch_native_auth_device".to_owned(),
                "device-cookie".to_owned()
            ),
            ("hatch_sess".to_owned(), "old-session".to_owned()),
            ("hatch_vml".to_owned(), "vml-cookie".to_owned()),
        ])
    );
}

fn muse_cookies() -> std::collections::BTreeMap<String, String> {
    std::collections::BTreeMap::from([
        ("hatch_sess".to_owned(), "old-session".to_owned()),
        ("theme".to_owned(), "dark".to_owned()),
    ])
}

fn error<T>(
    result: Result<T, (UpstreamFailureKind, String)>,
    message: &str,
) -> (UpstreamFailureKind, String) {
    match result {
        Err(error) => error,
        Ok(_) => panic!("{message}"),
    }
}
