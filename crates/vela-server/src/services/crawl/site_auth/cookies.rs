use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct SiteCookie {
    pub(super) name: String,
    pub(super) value: String,
    pub(super) domain: String,
    pub(super) host_only: bool,
    pub(super) path: String,
    pub(super) secure: bool,
    pub(super) expires_at: Option<i64>,
}

impl Drop for SiteCookie {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.name.zeroize();
        self.value.zeroize();
    }
}

impl fmt::Debug for SiteCookie {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SiteCookie")
            .field("name", &"[REDACTED]")
            .field("value", &"[REDACTED]")
            .field("domain", &self.domain)
            .field("host_only", &self.host_only)
            .field("path", &self.path)
            .field("secure", &self.secure)
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CookieImportError {
    Invalid,
    Empty,
}

pub(super) fn parse_import(
    input: &str,
    allowed_hosts: &[String],
) -> Result<Vec<SiteCookie>, CookieImportError> {
    let input = input.trim();
    if input.is_empty() {
        return Err(CookieImportError::Invalid);
    }

    let parsed = if input.starts_with('{') || input.starts_with('[') {
        let value = serde_json::from_str::<Value>(input).map_err(|_| CookieImportError::Invalid)?;
        let values = value
            .as_array()
            .or_else(|| value.get("cookies").and_then(Value::as_array))
            .ok_or(CookieImportError::Invalid)?;
        values
            .iter()
            .filter_map(|value| parse_json_cookie(value))
            .collect::<Vec<_>>()
    } else {
        parse_netscape(input)
    };

    let now = chrono::Utc::now().timestamp();
    let cookies = parsed
        .into_iter()
        .filter(|cookie| {
            cookie.expires_at.is_none_or(|expires_at| expires_at > now)
                && allowed_hosts
                    .iter()
                    .any(|host| applies_to_host(cookie, host))
        })
        .collect::<Vec<_>>();
    if cookies.is_empty() {
        return Err(CookieImportError::Empty);
    }
    Ok(cookies)
}

fn parse_json_cookie(value: &Value) -> Option<SiteCookie> {
    let name = value.get("name")?.as_str()?;
    let cookie_value = value.get("value")?.as_str()?;
    let domain = normalize_domain(value.get("domain")?.as_str()?)?;
    let host_only = value
        .get("hostOnly")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| {
            !value
                .get("domain")
                .and_then(Value::as_str)
                .is_some_and(|d| d.starts_with('.'))
        });
    let expires_at = value
        .get("expires")
        .or_else(|| value.get("expirationDate"))
        .and_then(|value| {
            value
                .as_f64()
                .or_else(|| value.as_i64().map(|value| value as f64))
        })
        .filter(|value| *value > 0.0)
        .map(|value| value.floor() as i64);

    make_cookie(
        name,
        cookie_value,
        domain,
        host_only,
        value.get("path").and_then(Value::as_str).unwrap_or("/"),
        value
            .get("secure")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        expires_at,
    )
}

fn parse_netscape(input: &str) -> Vec<SiteCookie> {
    input
        .lines()
        .filter_map(|line| {
            if line.trim().is_empty() || (line.starts_with('#') && !line.starts_with("#HttpOnly_"))
            {
                return None;
            }
            let fields = line.split('\t').collect::<Vec<_>>();
            if fields.len() != 7 {
                return None;
            }
            let domain = fields[0].strip_prefix("#HttpOnly_").unwrap_or(fields[0]);
            let domain = normalize_domain(domain)?;
            let include_subdomains = fields[1].eq_ignore_ascii_case("true");
            let secure = fields[3].eq_ignore_ascii_case("true");
            let expires_at = fields[4].parse::<i64>().ok().filter(|value| *value > 0);
            make_cookie(
                fields[5],
                fields[6],
                domain,
                !include_subdomains,
                fields[2],
                secure,
                expires_at,
            )
        })
        .collect()
}

fn make_cookie(
    name: &str,
    value: &str,
    domain: String,
    host_only: bool,
    path: &str,
    secure: bool,
    expires_at: Option<i64>,
) -> Option<SiteCookie> {
    if name.is_empty()
        || !name.bytes().all(is_cookie_name_byte)
        || value.is_empty()
        || !value.bytes().all(is_cookie_value_byte)
        || !path.starts_with('/')
        || path.bytes().any(|byte| byte.is_ascii_control())
    {
        return None;
    }
    Some(SiteCookie {
        name: name.to_owned(),
        value: value.to_owned(),
        domain,
        host_only,
        path: path.to_owned(),
        secure,
        expires_at,
    })
}

fn normalize_domain(domain: &str) -> Option<String> {
    let domain = domain.trim().trim_start_matches('.').trim_end_matches('.');
    let normalized = domain.to_ascii_lowercase();
    let valid_ip = normalized.parse::<std::net::IpAddr>().is_ok();
    let valid_domain = normalized.split('.').count() >= 2
        && normalized.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        });
    (valid_ip || valid_domain).then_some(normalized)
}

pub(super) fn applies_to_host(cookie: &SiteCookie, host: &str) -> bool {
    if cookie.host_only {
        host.eq_ignore_ascii_case(&cookie.domain)
    } else {
        host.eq_ignore_ascii_case(&cookie.domain)
            || host
                .to_ascii_lowercase()
                .strip_suffix(&cookie.domain)
                .is_some_and(|prefix| prefix.ends_with('.'))
    }
}

fn is_cookie_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)
}

fn is_cookie_value_byte(byte: u8) -> bool {
    (0x21..=0x7e).contains(&byte) && !b"\"(),;\\".contains(&byte)
}

#[cfg(test)]
mod tests {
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
}
