//! Pure text helpers: remote URL safety, credential redaction, stderr classification.

use super::SyncErrorKind;

const SECRET_MARKERS: [&str; 5] = ["token=", "password=", "passwd=", "access_token=", "auth="];

pub fn is_unsafe_remote(remote: &str) -> bool {
    // `ssh://git@host/...` names a user but carries no secret, so it is allowed.
    let has_userinfo = remote.split_once("://").is_some_and(|(scheme, rest)| {
        rest.split('/').next().is_some_and(|authority| {
            authority.rsplit_once('@').is_some_and(|(user, _)| {
                !(scheme.eq_ignore_ascii_case("ssh") && !user.is_empty() && !user.contains(':'))
            })
        })
    });
    let lower = remote.to_ascii_lowercase();
    has_userinfo || SECRET_MARKERS.iter().any(|marker| lower.contains(marker))
}

pub fn safe_remote(remote: &str) -> String {
    let redacted = if let Some((base, query)) = remote.split_once('?') {
        let lower = query.to_ascii_lowercase();
        if SECRET_MARKERS.iter().any(|marker| lower.contains(marker)) {
            format!("{base}?[redacted]")
        } else {
            remote.to_string()
        }
    } else {
        remote.to_string()
    };
    redacted
        .split_once("://")
        .map(|(scheme, rest)| {
            format!(
                "{scheme}://{}",
                rest.rsplit_once('@').map(|(_, host)| host).unwrap_or(rest)
            )
        })
        .unwrap_or_else(|| "remote URL contains credentials".into())
}

/// Redact credentials from tool output and collapse whitespace.
pub fn sanitize(message: &str) -> String {
    let mut output = String::new();
    for token in message.split_whitespace() {
        if !output.is_empty() {
            output.push(' ');
        }
        let token = token.trim_matches(|ch: char| matches!(ch, ',' | ';' | ')' | '(' | '"' | '\''));
        if token.contains("://") && token.contains('@') {
            output.push_str(&safe_remote(token));
        } else if token.to_ascii_lowercase().contains("token=")
            || token.to_ascii_lowercase().contains("password=")
        {
            output.push_str("[redacted]");
        } else {
            output.push_str(token);
        }
    }
    output
}

/// Map git stderr to an error kind: `Auth`, `Network`, else `Git`.
pub fn classify_stderr(stderr: &str) -> SyncErrorKind {
    let lowered = stderr.to_ascii_lowercase();
    if lowered.contains("authentication failed")
        || lowered.contains("permission denied (publickey)")
        || lowered.contains("could not read username")
        || lowered.contains("access denied")
    {
        SyncErrorKind::Auth
    } else if lowered.contains("could not resolve host")
        || lowered.contains("network is unreachable")
        || lowered.contains("connection timed out")
        || lowered.contains("failed to connect")
    {
        SyncErrorKind::Network
    } else {
        SyncErrorKind::Git
    }
}

pub(super) fn hostname() -> String {
    #[cfg(unix)]
    {
        let mut bytes = [0u8; 256];
        let result = unsafe { libc::gethostname(bytes.as_mut_ptr().cast(), bytes.len()) };
        if result == 0 {
            let end = bytes
                .iter()
                .position(|byte| *byte == 0)
                .unwrap_or(bytes.len());
            let value = String::from_utf8_lossy(&bytes[..end]).trim().to_string();
            if !value.is_empty() {
                return value;
            }
        }
    }
    "unknown-host".into()
}
