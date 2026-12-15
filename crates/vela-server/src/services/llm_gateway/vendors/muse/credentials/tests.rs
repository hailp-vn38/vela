use base64::Engine as _;

use super::super::config::{has_required_cookies, parse_accounts, parse_cookie_header};
use super::{ParsedMuseCredential, build_wss_url, get_wss_expiry_unix_secs, merge_set_cookies};

#[test]
fn credential_parser_accepts_single_hatch_sess_wss_hybrid_and_init_json() {
    // 1. Single hatch_sess cookie
    let c1 = ParsedMuseCredential::parse("hatch_sess=secret_cookie_val").expect("single cookie");
    assert_eq!(
        c1.cookie_header.as_deref(),
        Some("hatch_sess=secret_cookie_val")
    );
    assert!(c1.wss_url.is_none());
    assert!(!format!("{c1:?}").contains("secret_cookie_val"));
    assert!(format!("{c1:?}").contains("[REDACTED]"));

    // 2. Direct wss:// URL
    let wss = build_wss_url("vm-123", "s0:eyJ.eyJ.sig", "notary-xyz");
    let c2 = ParsedMuseCredential::parse(&wss).expect("direct wss");
    assert_eq!(c2.wss_url.as_deref(), Some(wss.as_str()));
    assert!(c2.cookie_header.is_none());
    assert!(!format!("{c2:?}").contains("notary-xyz"));

    // 3. Hybrid ("wss://...\nhatch_sess=...")
    let hybrid = format!("{wss}\nhatch_sess=hybrid_secret; theme=dark");
    let c3 = ParsedMuseCredential::parse(&hybrid).expect("hybrid");
    assert_eq!(c3.wss_url.as_deref(), Some(wss.as_str()));
    assert_eq!(
        c3.cookie_header.as_deref(),
        Some("hatch_sess=hybrid_secret")
    );
    assert_eq!(
        c3.to_hybrid_string(),
        format!("{wss}\nhatch_sess=hybrid_secret")
    );

    // 4. __HATCH_GATEWAY_INIT__ JSON
    let init_json = r#"{"vmName":"vm-init-9","authToken":"tok-abc","noiseNotaryToken":"notary-9"}"#;
    let c4 = ParsedMuseCredential::parse(init_json).expect("init json");
    let built_wss = c4.wss_url.as_deref().expect("wss built from init json");
    assert!(built_wss.starts_with("wss://hatch.metaaivm.com/v1/noise?"));
    assert!(built_wss.contains("vm_id=vm-init-9"));
    assert!(built_wss.contains("auth_token=tok-abc"));

    // Verify MuseAccountCredential Debug redaction as well
    let accs = parse_accounts(&hybrid);
    assert_eq!(accs.len(), 1);
    assert_eq!(accs[0].vm_id.as_deref(), Some("vm-123"));
    let acc_dbg = format!("{:?}", accs[0]);
    assert!(!acc_dbg.contains("hybrid_secret"));
    assert!(!acc_dbg.contains("notary-xyz"));
}

#[test]
fn wss_expiry_extracts_notary_timeout_and_s0_prefixed_jwt_exp() {
    let jwt_payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(r#"{"exp":1893457000,"iat":1893400000}"#);
    let auth_token = format!("s0:eyJhbGciOiJIUzI1NiJ9.{jwt_payload}.sig");

    // Raw timeout:<unix> in notary_token
    let wss_raw = build_wss_url("vm-1", &auth_token, "v1.timeout:1893456000.sig");
    assert_eq!(get_wss_expiry_unix_secs(&wss_raw), Some(1_893_456_000));

    // Base64-encoded timeout:<unix> in notary_token where JWT exp is smaller
    let b64_notary =
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("meta:timeout:1893499000");
    let wss_b64 = build_wss_url("vm-1", &auth_token, &format!("hdr.{b64_notary}.sig"));
    assert_eq!(get_wss_expiry_unix_secs(&wss_b64), Some(1_893_457_000));

    // Set-Cookie merge ignores Max-Age=0 deletion headers
    let mut headers = reqwest::header::HeaderMap::new();
    headers.append(
        reqwest::header::SET_COOKIE,
        "hatch_sess=deleted; Max-Age=0; Path=/".parse().unwrap(),
    );
    headers.append(
        reqwest::header::SET_COOKIE,
        "hatch_gw=new_gw; Path=/; HttpOnly".parse().unwrap(),
    );
    let merged = merge_set_cookies("hatch_sess=keep_me", &headers);
    assert_eq!(merged, "hatch_gw=new_gw; hatch_sess=keep_me");
    assert!(has_required_cookies(&parse_cookie_header(&merged)));
}
