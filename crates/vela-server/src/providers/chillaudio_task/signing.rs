//! Request signing for the ChillAudio task API and its media upload service.

use base64::Engine;
use md5::{Digest, Md5};
use ring::{digest, hmac};
use rsa::{Pkcs1v15Encrypt, RsaPublicKey, pkcs8::DecodePublicKey};

const VOD_REGION: &str = "sdwdmwlll";
const VOD_SERVICE: &str = "vod";

/// Public key the service uses to check the TTS payload `sign` field (PKCS#1 v1.5 encryption).
const PAYLOAD_SIGN_KEY_DER_BASE64: &str = concat!(
    "MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAmTd34Lw4b7IuldSXh/zY",
    "CMla+ITdGG5TeWz6ad+OySd4r+IrY45AoqrYUxhQ2dl+7z+i7r/5vEa8rr39BYfB",
    "8AGMQLmZA8HmgpWBsqrn/V6daUALkKnkLb70Fn32CJigIuGXAYqxUdGuI340aC+0",
    "v5Es3puJsHyzf01/AelE4Cdc6bZhQrASJLBh8R3BQToYClmDVSDUQk28o8sl/guA",
    "Z4n303Vj+6Siv1HayPCdV6kpVVnMBAG4+umUbwGmn132N3fgpzLarFF3XyWmS1zh",
    "D/J07iM/rP8GDO9IskHNHd2phrO0G6KzrcFAnTBHjVv+hCBEfzN/no3FNA9AuC36",
    "mwIDAQAB",
);

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(super) fn md5_hex(data: &[u8]) -> String {
    hex(&Md5::digest(data))
}

fn sha256_hex(data: &[u8]) -> String {
    hex(digest::digest(&digest::SHA256, data).as_ref())
}

/// `sign` header: MD5 over the last seven characters of the URL path and device identity.
pub(super) fn request_sign(path: &str, appvr: &str, device_time: &str, tdid: &str) -> String {
    let tail = &path[path.len().saturating_sub(7)..];
    md5_hex(format!("9e2c|{tail}|3|{appvr}|{device_time}|{tdid}|11ac").as_bytes())
}

/// TTS payload `sign`: RSA PKCS#1 v1.5 encryption of the app, device and SSML digest.
pub(super) fn payload_sign(
    ssml: &str,
    extra_info: &str,
    device_id: &str,
    app_id: &str,
) -> Result<String, rsa::Error> {
    let input = format!(
        "appid:{app_id}&did:{device_id}&creditDisable:false&ssml:{}&extraInfo:{extra_info}",
        md5_hex(ssml.as_bytes())
    );
    let der = base64::engine::general_purpose::STANDARD
        .decode(PAYLOAD_SIGN_KEY_DER_BASE64)
        .expect("embedded payload key is valid base64");
    let key = RsaPublicKey::from_public_key_der(&der).expect("embedded payload key is valid DER");
    let encrypted = key.encrypt(
        &mut rsa::rand_core::OsRng,
        Pkcs1v15Encrypt,
        input.as_bytes(),
    )?;
    Ok(base64::engine::general_purpose::STANDARD.encode(encrypted))
}

fn uri_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub(super) fn canonical_query(pairs: &[(&str, &str)]) -> String {
    let mut sorted = pairs.to_vec();
    sorted.sort_unstable();
    sorted
        .iter()
        .map(|(key, value)| format!("{}={}", uri_encode(key), uri_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Temporary upload credentials returned by `upload_sign`.
pub(super) struct UploadCredentials {
    pub(super) access_key_id: String,
    pub(super) secret_access_key: String,
    pub(super) session_token: String,
}

/// AWS SigV4-style `Authorization` header used by the upload service.
pub(super) fn upload_authorization(
    method: &str,
    path: &str,
    query: &[(&str, &str)],
    body: &[u8],
    credentials: &UploadCredentials,
    amz_date: &str,
) -> String {
    let date = &amz_date[..8];
    let scope = format!("{date}/{VOD_REGION}/{VOD_SERVICE}/aws4_request");
    let signed_headers = "x-amz-date;x-amz-security-token";
    let canonical_request = [
        method.to_owned(),
        path.to_owned(),
        canonical_query(query),
        format!(
            "x-amz-date:{amz_date}\nx-amz-security-token:{}\n",
            credentials.session_token
        ),
        signed_headers.to_owned(),
        sha256_hex(body),
    ]
    .join("\n");
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
        sha256_hex(canonical_request.as_bytes())
    );
    let mut key = format!("AWS4{}", credentials.secret_access_key).into_bytes();
    for part in [date, VOD_REGION, VOD_SERVICE, "aws4_request"] {
        key = hmac_sha256(&key, part.as_bytes());
    }
    let signature = hex(&hmac_sha256(&key, string_to_sign.as_bytes()));
    format!(
        "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
        credentials.access_key_id
    )
}

fn hmac_sha256(key: &[u8], message: &[u8]) -> Vec<u8> {
    hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), message)
        .as_ref()
        .to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Expected values come from the reference Python implementation (capcut_tts_api.signer).
    #[test]
    fn request_sign_matches_reference() {
        assert_eq!(
            request_sign(
                "/lv/v1/common_task/new",
                "8.7.0",
                "1700000000",
                "12345678901234567890"
            ),
            "d364889b9d6a296eba28bb3d6ab8fb5a"
        );
    }

    #[test]
    fn body_stub_matches_reference() {
        assert_eq!(
            md5_hex(r#"{"a":"á"}"#.as_bytes()),
            "9a63bb3f61ac44549f377bb33d7c3ecd"
        );
    }

    const QUERY: &[(&str, &str)] = &[
        ("Action", "ApplyUploadInner"),
        ("SpaceName", "sp ace"),
        ("UseQuic", "false"),
        ("Version", "2020-11-19"),
        ("device_platform", "win"),
    ];

    fn credentials() -> UploadCredentials {
        UploadCredentials {
            access_key_id: "AKID".into(),
            secret_access_key: "SECRET".into(),
            session_token: "TOKEN".into(),
        }
    }

    #[test]
    fn canonical_query_matches_reference() {
        assert_eq!(
            canonical_query(QUERY),
            "Action=ApplyUploadInner&SpaceName=sp%20ace&UseQuic=false&Version=2020-11-19&device_platform=win"
        );
    }

    #[test]
    fn upload_authorization_matches_reference() {
        let prefix = "AWS4-HMAC-SHA256 Credential=AKID/20260101/sdwdmwlll/vod/aws4_request, SignedHeaders=x-amz-date;x-amz-security-token, Signature=";
        assert_eq!(
            upload_authorization(
                "GET",
                "/top/v1",
                QUERY,
                b"",
                &credentials(),
                "20260101T000000Z"
            ),
            format!("{prefix}f4354938b9ef4d3f9eabe008531dcbde7b87891ae0b2929bf8ca490cd8dadc9b")
        );
        assert_eq!(
            upload_authorization(
                "POST",
                "/top/v1",
                QUERY,
                br#"{"x":1}"#,
                &credentials(),
                "20260101T000000Z"
            ),
            format!("{prefix}91c9657787b852557a7f25a19b3e04ee55d3b925fb8b4509ac3215cf374ac457")
        );
    }

    #[test]
    fn payload_sign_is_one_rsa_block() {
        let sign = payload_sign("<speak/>", "{}", "1", "359289").unwrap();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(sign)
            .unwrap();
        assert_eq!(bytes.len(), 256);
    }
}
