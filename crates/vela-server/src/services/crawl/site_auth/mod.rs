mod cookies;
use crate::database::crawl::site_auth as store;
mod verify;

use std::fmt;
use std::sync::Arc;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Serialize;
use thiserror::Error;
use zeroize::Zeroizing;

use crate::database::{
    Database, credentials,
    secrets::{SecretRef, SecretResolver, SecretValue},
};

use self::{
    cookies::{CookieImportError, SiteCookie, parse_import},
    store::{SessionRecord, SiteSessionStore},
};
use super::flow::{AuthSpec, CrawlFlow};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthStatus {
    NotRequired,
    Ready,
    NeedsLogin,
    NeedsCredential,
    Unavailable,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum AuthError {
    #[error("a user login is required")]
    NeedsHuman,
    #[error("this flow does not use captured cookies")]
    Unsupported,
    #[error("cookie import is invalid")]
    InvalidImport,
    #[error("cookie import exceeds the size limit")]
    TooLarge,
    #[error("site session storage failed")]
    Storage,
    #[error("site session encryption is unavailable")]
    Encryption,
    #[error("site session decryption is unavailable")]
    Decryption,
    #[error("site session verification is unavailable")]
    VerificationUnavailable,
}

pub struct SiteSession {
    flow_id: String,
    cookies: Vec<SiteCookie>,
    pub(super) generation: i64,
}

impl fmt::Debug for SiteSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SiteSession")
            .field("cookies", &"[REDACTED]")
            .field("generation", &self.generation)
            .finish()
    }
}

impl SiteSession {
    pub(super) fn belongs_to(&self, flow_id: &str) -> bool {
        self.flow_id == flow_id
    }

    pub(super) fn http_cookies(&self, allowed_hosts: &[String]) -> Vec<web_crawl::HttpCookie> {
        let now = jiff::Timestamp::now().as_second();
        allowed_hosts
            .iter()
            .flat_map(|host| {
                self.cookies
                    .iter()
                    .filter(move |cookie| {
                        cookie.expires_at.is_none_or(|expires_at| expires_at > now)
                            && cookies::applies_to_host(cookie, host)
                    })
                    .map(move |cookie| web_crawl::HttpCookie {
                        host: host.to_ascii_lowercase(),
                        name: cookie.name.clone(),
                        value: cookie.value.clone(),
                        path: cookie.path.clone(),
                        secure: cookie.secure,
                    })
            })
            .collect()
    }
}

#[derive(Clone)]
pub struct SiteSessions {
    store: SiteSessionStore,
    secret_resolver: Arc<dyn SecretResolver>,
}

impl SiteSessions {
    pub fn new(database: &Database, secret_resolver: Arc<dyn SecretResolver>) -> Self {
        Self {
            store: SiteSessionStore::new(database),
            secret_resolver,
        }
    }

    pub async fn import_cookies(&self, flow: &CrawlFlow, input: &str) -> Result<(), AuthError> {
        if !matches!(&flow.auth, AuthSpec::CapturedCookies { .. }) {
            return Err(AuthError::Unsupported);
        }
        let cookies = parse_import(input, &flow.allowed_hosts).map_err(|error| match error {
            CookieImportError::Invalid | CookieImportError::Empty => AuthError::InvalidImport,
        })?;
        let serialized =
            Zeroizing::new(serde_json::to_vec(&cookies).map_err(|_| AuthError::InvalidImport)?);
        let encoded = Zeroizing::new(URL_SAFE_NO_PAD.encode(&serialized[..]));
        let secret = SecretValue::new(encoded.to_string());
        if !credentials::valid_input(&secret) {
            return Err(AuthError::TooLarge);
        }
        let sealed = self
            .secret_resolver
            .seal(&secret, &format!("crawl_session:{}", flow.id))
            .map_err(|_| AuthError::Encryption)?;
        self.store
            .put(&flow.id, &sealed, jiff::Timestamp::now().as_millisecond())
            .await
    }

    pub async fn session_for(&self, flow: &CrawlFlow) -> Result<SiteSession, AuthError> {
        if !matches!(&flow.auth, AuthSpec::CapturedCookies { .. }) {
            return Err(AuthError::Unsupported);
        }
        let Some(record) = self.store.get(&flow.id).await? else {
            return Err(AuthError::NeedsHuman);
        };
        if record.state != "ready" {
            return Err(AuthError::NeedsHuman);
        }
        let session = self.open_session(&flow.id, &record)?;
        if session.cookies.is_empty() {
            self.store.invalidate(&flow.id, record.captured_at).await?;
            return Err(AuthError::NeedsHuman);
        }
        if let AuthSpec::CapturedCookies {
            verify: Some(verify),
            ..
        } = &flow.auth
        {
            match verify::verify_session(flow, &session, verify).await {
                verify::Verification::Valid => {}
                verify::Verification::Invalid => {
                    self.store.invalidate(&flow.id, record.captured_at).await?;
                    return Err(AuthError::NeedsHuman);
                }
                verify::Verification::Unavailable => {
                    return Err(AuthError::VerificationUnavailable);
                }
            }
        }
        Ok(session)
    }

    pub async fn invalidate(
        &self,
        flow_id: &str,
        generation: i64,
    ) -> Result<Option<i64>, AuthError> {
        self.store.invalidate(flow_id, generation).await
    }

    pub async fn status(&self, flow: &CrawlFlow) -> Result<AuthStatus, AuthError> {
        if !matches!(&flow.auth, AuthSpec::CapturedCookies { .. }) {
            return Ok(match &flow.auth {
                AuthSpec::None { .. } => AuthStatus::NotRequired,
                AuthSpec::Header { .. } => AuthStatus::NeedsCredential,
                AuthSpec::Form { .. } => AuthStatus::NeedsLogin,
                AuthSpec::CapturedCookies { .. } => unreachable!(),
            });
        }
        let Some(record) = self.store.get(&flow.id).await? else {
            return Ok(AuthStatus::NeedsLogin);
        };
        if record.state != "ready" {
            return Ok(AuthStatus::NeedsLogin);
        }
        match self.open_session(&flow.id, &record) {
            Ok(session) if !session.cookies.is_empty() => Ok(AuthStatus::Ready),
            Ok(_) => Ok(AuthStatus::NeedsLogin),
            Err(_) => Ok(AuthStatus::Unavailable),
        }
    }

    pub(super) async fn generation(&self, flow_id: &str) -> Result<Option<i64>, AuthError> {
        Ok(self
            .store
            .get(flow_id)
            .await?
            .map(|record| record.captured_at))
    }

    fn open_session(
        &self,
        flow_id: &str,
        record: &SessionRecord,
    ) -> Result<SiteSession, AuthError> {
        let reference = credentials::reference(
            &format!("crawl_session:{flow_id}"),
            Some(&record.sealed_jar),
            None,
        )
        .ok_or(AuthError::Decryption)?;
        let reference = SecretRef::parse(reference).map_err(|_| AuthError::Decryption)?;
        let encoded = self
            .secret_resolver
            .resolve(&reference)
            .map_err(|_| AuthError::Decryption)?;
        if !credentials::valid_input(&encoded) {
            return Err(AuthError::Decryption);
        }
        let bytes = Zeroizing::new(
            URL_SAFE_NO_PAD
                .decode(encoded.expose())
                .map_err(|_| AuthError::Decryption)?,
        );
        let mut cookies: Vec<SiteCookie> =
            serde_json::from_slice(&bytes).map_err(|_| AuthError::Decryption)?;
        let now = jiff::Timestamp::now().as_second();
        cookies.retain(|cookie| cookie.expires_at.is_none_or(|expires_at| expires_at > now));
        Ok(SiteSession {
            flow_id: flow_id.to_owned(),
            cookies,
            generation: record.captured_at,
        })
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
