use super::*;

fn allowed_hosts() -> Vec<String> {
    vec!["forum.example.com".into()]
}

#[test]
fn imports_devtools_json_and_discards_other_domains() {
    let cookies = parse_import(
            r#"{"cookies":[
                {"name":"session","value":"secret-value","domain":".example.com","path":"/","secure":true},
                {"name":"tracker","value":"other-secret","domain":"evil.example","path":"/"}
            ]}"#,
            &allowed_hosts(),
        )
        .expect("valid DevTools cookie export");

    assert_eq!(cookies.len(), 1);
    assert_eq!(cookies[0].name, "session");
    assert_eq!(cookies[0].domain, "example.com");
    assert!(!cookies[0].host_only);
    assert!(!format!("{:?}", cookies[0]).contains("secret-value"));
}

#[test]
fn imports_netscape_cookie_file_and_discards_unrelated_hosts() {
    let cookies = parse_import(
            "# Netscape HTTP Cookie File\n.example.com\tTRUE\t/\tFALSE\t0\tsession\tsecret-value\n.other.test\tTRUE\t/\tFALSE\t0\tother\tother-secret\n",
            &allowed_hosts(),
        )
        .expect("valid Netscape cookie file");

    assert_eq!(cookies.len(), 1);
    assert_eq!(cookies[0].name, "session");
    assert_eq!(cookies[0].value, "secret-value");
    assert!(!cookies[0].host_only);
}

#[test]
fn rejects_imports_with_no_cookies_for_allowed_hosts() {
    assert!(matches!(
        parse_import(
            r#"[{"name":"session","value":"secret","domain":"other.test"}]"#,
            &allowed_hosts(),
        ),
        Err(CookieImportError::Empty)
    ));
}
