use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use serde_json::Value;

use crate::{
    browser::{Browser, BrowserAvailability, BrowserRole, CookieParam, SessionRequest, WaitUntil},
    providers::llm::gateway::muse::pool::UpstreamFailureKind,
};

use super::{
    config::{COOKIE_DOMAIN, NEW_THREAD_URL, SITE_URL, format_cookie_header},
    credentials::{BootstrappedMuseSession, build_wss_url},
};

const BROWSER_OPERATION_TIMEOUT: Duration = Duration::from_secs(20);

const EXTRACT_GATEWAY_INIT_JS: &str = r#"(async () => {
    const g = window.__HATCH_GATEWAY_INIT__;
    if (g && (g.authToken || g.token) && (g.vmName || g.vmId || g.vm_id)) {
        return {
            vmId: g.vmName || g.vmId || g.vm_id,
            authToken: g.authToken || g.token,
            notaryToken: g.noiseNotaryToken || g.notaryToken || g.notary_token || ""
        };
    }
    const sResp = await fetch("/api/session?vm_state=live", { credentials: "include" });
    if (sResp.status === 401) {
        return { unauthorized: true, status: sResp.status };
    }
    if (!sResp.ok) {
        return { error: "session_http_" + sResp.status };
    }
    const s = await sResp.json();
    const firstVm = Array.isArray(s.vms) && s.vms.length > 0 ? s.vms[0] : null;
    const vmId = s.vmId || s.vm_id || s.vm_name || s.vmName || (firstVm && (firstVm.vm_id || firstVm.vmId || firstVm.id)) || "";
    const endpointUrl = s.endpointUrl || s.endpoint_url || (firstVm && (firstVm.endpointUrl || firstVm.endpoint_url)) || (vmId ? ("wss://" + vmId + ".metaaivm.com/") : "");
    const email = s.email || (s.user && s.user.email) || "";
    if (!vmId || !endpointUrl) {
        return { error: "missing_vm_or_endpoint" };
    }
    const tResp = await fetch("/api/hatch/token", {
        method: "POST",
        credentials: "include",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ vmAddress: endpointUrl, vmName: vmId })
    });
    if (!tResp.ok) {
        return { error: "token_http_" + tResp.status };
    }
    const t = await tResp.json();
    return {
        vmId,
        authToken: t.token || t.authToken || "",
        notaryToken: t.notary_token || t.noiseNotaryToken || t.notaryToken || "",
        email
    };
})()"#;

static TRUSTED_FALLBACK_UNAVAILABLE_LOGGED: AtomicBool = AtomicBool::new(false);

pub(crate) async fn extract_wss_via_browser(
    browser: &dyn Browser,
    cookies: &BTreeMap<String, String>,
) -> Result<BootstrappedMuseSession, (UpstreamFailureKind, String)> {
    if let BrowserAvailability::Unavailable { reason } = browser.availability(BrowserRole::Trusted)
    {
        if !TRUSTED_FALLBACK_UNAVAILABLE_LOGGED.swap(true, Ordering::Relaxed) {
            tracing::warn!(%reason, "Muse browser fallback is disabled because the Trusted role is unavailable");
        }
        return Err((
            UpstreamFailureKind::Transient,
            "Muse browser fallback unavailable".to_owned(),
        ));
    }

    let cookie_params = cookies
        .iter()
        .map(|(name, value)| CookieParam {
            name: name.clone(),
            value: value.clone(),
            domain: COOKIE_DOMAIN.to_owned(),
            path: "/".to_owned(),
            secure: true,
            expires: 0.0,
        })
        .collect();
    let session = browser
        .open_session(SessionRequest {
            role: BrowserRole::Trusted,
            cookies: cookie_params,
            block_resources: vec![],
            allowed_hosts: vec![],
        })
        .await
        .map_err(|_| {
            (
                UpstreamFailureKind::Transient,
                "Muse browser session unavailable".to_owned(),
            )
        })?;

    let result = async {
        session
            .navigate(NEW_THREAD_URL, WaitUntil::Load, BROWSER_OPERATION_TIMEOUT)
            .await
            .map_err(|_| {
                (
                    UpstreamFailureKind::Transient,
                    "Muse browser navigation failed".to_owned(),
                )
            })?;
        let value = session
            .evaluate_json(EXTRACT_GATEWAY_INIT_JS, true, BROWSER_OPERATION_TIMEOUT)
            .await
            .map_err(|_| {
                (
                    UpstreamFailureKind::Transient,
                    "Muse browser evaluation failed".to_owned(),
                )
            })?;
        if value
            .get("unauthorized")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Err((
                UpstreamFailureKind::AuthInvalid,
                "Muse session unauthorized in browser fallback".to_owned(),
            ));
        }
        let vm_id = value
            .get("vmId")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                (
                    UpstreamFailureKind::Transient,
                    "Muse browser fallback missing vmId".to_owned(),
                )
            })?
            .to_owned();
        let auth_token = value
            .get("authToken")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                (
                    UpstreamFailureKind::Transient,
                    "Muse browser fallback missing authToken".to_owned(),
                )
            })?;
        let notary_token = value
            .get("notaryToken")
            .and_then(Value::as_str)
            .unwrap_or("");
        let discovered_email = value
            .get("email")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|email| !email.is_empty())
            .map(ToOwned::to_owned);
        let refreshed_cookies = session
            .cookies(&[SITE_URL, NEW_THREAD_URL])
            .await
            .map(|returned| {
                returned
                    .into_iter()
                    .map(|cookie| (cookie.name, cookie.value.expose().to_owned()))
                    .collect::<BTreeMap<_, _>>()
            })
            .unwrap_or_else(|_| cookies.clone());
        let merged_cookies = if refreshed_cookies.contains_key("hatch_sess") {
            refreshed_cookies
        } else {
            cookies.clone()
        };
        Ok(BootstrappedMuseSession {
            wss_url: build_wss_url(&vm_id, auth_token, notary_token),
            cookie_header: format_cookie_header(&merged_cookies),
            vm_id: Some(vm_id),
            discovered_email,
        })
    }
    .await;

    session.close().await;
    result
}

#[cfg(test)]
mod tests;
