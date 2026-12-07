use std::{collections::BTreeMap, sync::Arc};

use serde::Serialize;
use serde_json::json;
use thiserror::Error;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use web_crawl::{CrawlReport, CrawledPage, StopReason};

use crate::{
    database::{Database, secrets::SecretResolver},
    services::crawl::{
        fetchers::{self, FetcherBuildError},
        flow::CrawlFlow,
        publish,
        site_auth::{AuthError, AuthStatus, SiteSessions},
        store::{CrawlFlowRepository, CrawlFlowRepositoryError, CrawlRunRecord},
    },
};

use crate::services::notification_hub::{
    NotificationContent, NotificationHub, NotificationSeverity, NotificationSourceKind,
    NotificationTopic,
};

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CrawlRunTrigger {
    Manual,
    Schedule,
}

impl CrawlRunTrigger {
    fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Schedule => "schedule",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct CrawlRunSummary {
    pub run_id: String,
    pub flow_id: String,
    pub status: String,
    pub changed: usize,
    pub unchanged: usize,
    pub failed: usize,
    pub stop_reason: Option<String>,
}

impl From<CrawlRunRecord> for CrawlRunSummary {
    fn from(record: CrawlRunRecord) -> Self {
        Self {
            run_id: record.id,
            flow_id: record.flow_id,
            status: record.status,
            changed: record.changed,
            unchanged: record.unchanged,
            failed: record.failed,
            stop_reason: record.stop_reason,
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CrawlServiceError {
    #[error("crawl flow was not found")]
    NotFound,
    #[error("crawl flow is disabled")]
    Disabled,
    #[error("crawl flow already has an active run")]
    ActiveRun,
    #[error("crawl flow change conflicts with a built-in flow")]
    Conflict,
    #[error("crawl flow definition is invalid")]
    InvalidFlow,
    #[error("crawl service storage failed")]
    Storage,
    #[error("crawl service is unavailable")]
    Unavailable,
    #[error("cookie import is invalid")]
    InvalidCookieImport,
    #[error("cookie import is too large")]
    CookieImportTooLarge,
}

impl CrawlServiceError {
    /// Stable code for logs and run records; never includes secret material.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::Disabled => "disabled",
            Self::ActiveRun => "active_run",
            Self::Conflict => "conflict",
            Self::InvalidFlow => "invalid_flow",
            Self::InvalidCookieImport => "invalid_cookie_import",
            Self::CookieImportTooLarge => "cookie_import_too_large",
            Self::Storage => "storage",
            Self::Unavailable => "unavailable",
        }
    }
}

type WikiOpener = Arc<dyn Fn() -> Option<wiki::Wiki> + Send + Sync>;

#[derive(Clone)]
pub struct CrawlService {
    repository: CrawlFlowRepository,
    secret_resolver: Arc<dyn SecretResolver>,
    site_sessions: SiteSessions,
    notification_hub: Option<Arc<NotificationHub>>,
    wiki_engine: Option<Arc<wiki::Wiki>>,
    /// Opens the shared wiki on the first run that needs it, when `wiki_engine` is not given.
    open_wiki: Option<WikiOpener>,
    admission: Arc<Semaphore>,
    stopping: CancellationToken,
}

impl CrawlService {
    pub fn new(
        database: Arc<Database>,
        secret_resolver: Arc<dyn SecretResolver>,
        wiki_engine: Option<Arc<wiki::Wiki>>,
        stopping: CancellationToken,
    ) -> Self {
        let site_sessions = SiteSessions::new(&database, Arc::clone(&secret_resolver));
        Self {
            repository: CrawlFlowRepository::new(&database),
            secret_resolver,
            site_sessions,
            notification_hub: None,
            wiki_engine,
            open_wiki: None,
            admission: Arc::new(Semaphore::new(1)),
            stopping,
        }
    }

    pub fn with_notification_hub(mut self, hub: Option<Arc<NotificationHub>>) -> Self {
        self.notification_hub = hub;
        self
    }

    /// Opens the wiki with `open` on the first run that needs it instead of at construction.
    pub(crate) fn with_wiki_opener(
        mut self,
        open: impl Fn() -> Option<wiki::Wiki> + Send + Sync + 'static,
    ) -> Self {
        self.open_wiki = Some(Arc::new(open));
        self
    }

    async fn wiki(&self) -> Option<Arc<wiki::Wiki>> {
        if let Some(wiki) = &self.wiki_engine {
            return Some(Arc::clone(wiki));
        }
        let open = self.open_wiki.clone()?;
        // Opening reads the vault from disk.
        let opened = tokio::task::spawn_blocking(move || open()).await.ok()??;
        Some(Arc::new(opened))
    }

    pub async fn run(
        &self,
        flow_id: &str,
        trigger: CrawlRunTrigger,
    ) -> Result<CrawlRunSummary, CrawlServiceError> {
        let run_id = self.enqueue(flow_id, trigger).await?;
        self.execute_queued(&run_id).await?;
        self.run_record(&run_id)
            .await?
            .map(CrawlRunSummary::from)
            .ok_or(CrawlServiceError::Storage)
    }

    pub async fn enqueue(
        &self,
        flow_id: &str,
        trigger: CrawlRunTrigger,
    ) -> Result<String, CrawlServiceError> {
        let flow = self.flow(flow_id).await?;
        if !flow.enabled {
            return Err(CrawlServiceError::Disabled);
        }
        let run_id = uuid::Uuid::new_v4().to_string();
        self.repository
            .enqueue_run(&run_id, flow_id, trigger.as_str())
            .await
            .map_err(map_repository_error)?;
        Ok(run_id)
    }

    pub async fn execute_queued(&self, run_id: &str) -> Result<(), CrawlServiceError> {
        let record = self
            .run_record(run_id)
            .await?
            .ok_or(CrawlServiceError::NotFound)?;
        if record.status != "queued" {
            return Ok(());
        }
        let permit = tokio::select! {
            _ = self.stopping.cancelled() => {
                self.finish(run_id, "interrupted", "cancelled", 0, 0, 0, None).await?;
                return Ok(());
            }
            permit = self.admission.acquire() => permit.map_err(|_| CrawlServiceError::Unavailable)?,
        };
        let result = self.execute_admitted(&record).await;
        drop(permit);
        if let Err(error) = &result {
            // A run left `running` would block every later enqueue for this flow until restart.
            let _ = self
                .finish(run_id, "finished", "error", 0, 0, 0, Some(error.code()))
                .await;
        }
        result
    }

    pub async fn recover_interrupted(&self) -> Result<(), CrawlServiceError> {
        self.repository
            .recover_interrupted()
            .await
            .map_err(map_repository_error)
    }

    pub async fn list_flows(
        &self,
    ) -> Result<Vec<super::store::StoredCrawlFlow>, CrawlServiceError> {
        self.repository.list().await.map_err(map_repository_error)
    }

    pub async fn flow(
        &self,
        flow_id: &str,
    ) -> Result<super::store::StoredCrawlFlow, CrawlServiceError> {
        self.repository
            .get(flow_id)
            .await
            .map_err(map_repository_error)?
            .ok_or(CrawlServiceError::NotFound)
    }

    pub async fn credential(&self, flow_id: &str) -> Result<Option<String>, CrawlServiceError> {
        self.repository
            .credential(flow_id)
            .await
            .map_err(map_repository_error)
    }

    pub async fn auth_status(&self, flow_id: &str) -> Result<AuthStatus, CrawlServiceError> {
        let flow = self.flow(flow_id).await?.flow;
        self.auth_status_for(&flow).await
    }

    /// Auth status for an already loaded flow, so listings do not reload every flow per row.
    pub async fn auth_status_for(&self, flow: &CrawlFlow) -> Result<AuthStatus, CrawlServiceError> {
        match &flow.auth {
            super::flow::AuthSpec::None { .. } => Ok(AuthStatus::NotRequired),
            super::flow::AuthSpec::Header { .. } => {
                if self.credential(&flow.id).await?.is_some() {
                    Ok(AuthStatus::Ready)
                } else {
                    Ok(AuthStatus::NeedsCredential)
                }
            }
            super::flow::AuthSpec::CapturedCookies { .. } => self
                .site_sessions
                .status(flow)
                .await
                .map_err(map_auth_error),
            super::flow::AuthSpec::Form { .. } => Ok(AuthStatus::NeedsLogin),
        }
    }

    pub async fn import_cookies(
        &self,
        flow_id: &str,
        input: &str,
    ) -> Result<(), CrawlServiceError> {
        let flow = self.flow(flow_id).await?.flow;
        self.site_sessions
            .import_cookies(&flow, input)
            .await
            .map_err(map_auth_error)
    }

    pub async fn set_credential(
        &self,
        flow_id: &str,
        credential: &str,
    ) -> Result<(), CrawlServiceError> {
        self.repository
            .set_credential(flow_id, credential)
            .await
            .map_err(map_repository_error)
    }

    pub async fn save_flow(&self, flow: &CrawlFlow) -> Result<(), CrawlServiceError> {
        self.repository
            .upsert_user(flow)
            .await
            .map_err(map_repository_error)
    }

    pub async fn set_enabled(&self, flow_id: &str, enabled: bool) -> Result<(), CrawlServiceError> {
        self.repository
            .set_enabled(flow_id, enabled)
            .await
            .map_err(map_repository_error)
    }

    pub async fn delete_user(&self, flow_id: &str) -> Result<(), CrawlServiceError> {
        self.repository
            .delete_user(flow_id)
            .await
            .map_err(map_repository_error)
    }

    pub async fn run_record(
        &self,
        run_id: &str,
    ) -> Result<Option<CrawlRunRecord>, CrawlServiceError> {
        self.repository
            .run(run_id)
            .await
            .map_err(map_repository_error)
    }

    pub async fn runs(
        &self,
        flow_id: &str,
        limit: u32,
    ) -> Result<Vec<CrawlRunRecord>, CrawlServiceError> {
        self.repository
            .runs(flow_id, limit)
            .await
            .map_err(map_repository_error)
    }

    pub async fn latest_runs(&self) -> Result<BTreeMap<String, CrawlRunRecord>, CrawlServiceError> {
        self.repository
            .latest_runs()
            .await
            .map_err(map_repository_error)
    }

    async fn execute_admitted(&self, record: &CrawlRunRecord) -> Result<(), CrawlServiceError> {
        self.repository
            .mark_started(&record.id)
            .await
            .map_err(map_repository_error)?;
        let flow = match self.flow(&record.flow_id).await {
            Ok(flow) if flow.enabled => flow.flow,
            Ok(_) => {
                return self
                    .finish(
                        &record.id,
                        "finished",
                        "disabled",
                        0,
                        0,
                        0,
                        Some("flow_disabled"),
                    )
                    .await;
            }
            Err(CrawlServiceError::NotFound) => {
                return self
                    .finish(
                        &record.id,
                        "finished",
                        "flow_not_found",
                        0,
                        0,
                        0,
                        Some("flow_not_found"),
                    )
                    .await;
            }
            Err(error) => return Err(error),
        };
        let Some(wiki_engine) = self.wiki().await else {
            return self
                .finish(
                    &record.id,
                    "finished",
                    "wiki_unavailable",
                    0,
                    0,
                    0,
                    Some("wiki_unavailable"),
                )
                .await;
        };
        let known = self
            .repository
            .known_pages(&flow.id)
            .await
            .map_err(map_repository_error)?;
        if matches!(&flow.auth, super::flow::AuthSpec::CapturedCookies { .. }) {
            return self
                .execute_captured_cookies(&flow, &wiki_engine, known, &record.id)
                .await;
        }
        let credential = self.credential(&flow.id).await?;
        let fetcher =
            match build_fetcher(&flow, credential.as_deref(), self.secret_resolver.as_ref()) {
                Ok(fetcher) => fetcher,
                Err(
                    FetcherBuildError::NeedsCredential | FetcherBuildError::CredentialUnavailable,
                ) => {
                    return self
                        .finish(
                            &record.id,
                            "needs_credential",
                            "credential_required",
                            0,
                            0,
                            0,
                            None,
                        )
                        .await;
                }
                Err(FetcherBuildError::NeedsLogin) => {
                    return self
                        .finish(
                            &record.id,
                            "needs_login",
                            "login_not_supported",
                            0,
                            0,
                            0,
                            None,
                        )
                        .await;
                }
            };

        let authenticated = matches!(&flow.auth, super::flow::AuthSpec::Header { .. });
        let cancel = self.stopping.child_token();
        let report =
            web_crawl::crawl(&flow.to_crawl_spec(), &known.known, &fetcher, None, cancel).await;
        self.persist_report(
            &flow,
            &wiki_engine,
            &report,
            known,
            &record.id,
            authenticated,
        )
        .await
    }

    async fn execute_captured_cookies(
        &self,
        flow: &CrawlFlow,
        wiki_engine: &wiki::Wiki,
        prior: super::store::StoredKnownPages,
        run_id: &str,
    ) -> Result<(), CrawlServiceError> {
        let mut combined = CrawlReport {
            known: prior.known.clone(),
            ..CrawlReport::default()
        };
        let mut changed_by_url = BTreeMap::<String, CrawledPage>::new();
        let mut last_auth_required_at = flow.crawl.seeds[0].clone();
        for attempt in 0..2 {
            let session = match self.site_sessions.session_for(flow).await {
                Ok(session) => session,
                Err(AuthError::NeedsHuman) => {
                    let generation = self
                        .site_sessions
                        .generation(&flow.id)
                        .await
                        .map_err(map_auth_error)?;
                    combined.stop = StopReason::AuthRequired {
                        at: last_auth_required_at,
                    };
                    if self
                        .site_sessions
                        .status(flow)
                        .await
                        .map_err(map_auth_error)?
                        == AuthStatus::NeedsLogin
                    {
                        self.notify_needs_login(flow, generation).await;
                    }
                    break;
                }
                Err(AuthError::VerificationUnavailable) => {
                    if attempt > 0 && matches!(&combined.stop, StopReason::AuthRequired { .. }) {
                        let generation = self
                            .site_sessions
                            .generation(&flow.id)
                            .await
                            .map_err(map_auth_error)?;
                        if self
                            .site_sessions
                            .status(flow)
                            .await
                            .map_err(map_auth_error)?
                            == AuthStatus::NeedsLogin
                        {
                            self.notify_needs_login(flow, generation).await;
                        }
                        break;
                    }
                    return self
                        .finish(
                            run_id,
                            "finished",
                            "auth_verification_unavailable",
                            0,
                            0,
                            1,
                            Some("auth_verification_unavailable"),
                        )
                        .await;
                }
                Err(error) => return Err(map_auth_error(error)),
            };
            let fetcher = build_cookie_fetcher(flow, &session)?;
            let report = web_crawl::crawl(
                &flow.to_crawl_spec(),
                &combined.known,
                &fetcher,
                None,
                self.stopping.child_token(),
            )
            .await;
            if let StopReason::AuthRequired { at } = &report.stop {
                last_auth_required_at = at.clone();
            }
            for page in report.changed {
                changed_by_url.insert(page.url.as_str().to_owned(), page);
            }
            combined.known = report.known;
            combined.unchanged += report.unchanged;
            combined.failed.extend(report.failed);
            combined.seen.extend(report.seen);
            combined.stop = report.stop;
            if matches!(&combined.stop, StopReason::AuthRequired { .. }) {
                let generation = self
                    .site_sessions
                    .invalidate(&flow.id, session.generation)
                    .await
                    .map_err(map_auth_error)?;
                if attempt == 0 {
                    continue;
                }
                if generation.is_some() {
                    self.notify_needs_login(flow, generation).await;
                }
            }
            break;
        }
        combined.changed = changed_by_url.into_values().collect();
        self.persist_report(flow, wiki_engine, &combined, prior, run_id, true)
            .await
    }

    async fn notify_needs_login(&self, flow: &CrawlFlow, generation: Option<i64>) {
        let Some(hub) = &self.notification_hub else {
            return;
        };
        let generation = generation
            .map(|value| value.to_string())
            .unwrap_or_else(|| "missing".into());
        let input = crate::services::notification_hub::NotificationInput {
            dedup_key: Some(format!("crawl_needs_login:{}:{generation}", flow.id)),
            content: NotificationContent {
                topic: NotificationTopic::TaskFailed,
                severity: NotificationSeverity::Warning,
                title: format!("Cần đăng nhập lại: {}", flow.title),
                body: "Phiên đăng nhập của Crawl Flow đã hết hạn. Hãy nhập cookie mới để tiếp tục."
                    .into(),
                source_kind: Some(NotificationSourceKind::System),
                source_id: Some(flow.id.clone()),
            },
            metadata: json!({
                "flow_id": flow.id,
                "resource_href": format!("/crawl/flows/{}", flow.id),
            }),
        };
        if hub.publish(input).await.is_err() {
            tracing::warn!(
                event = "crawl_needs_login_notification_failed",
                "Crawl login notification could not be published"
            );
        }
    }

    async fn persist_report(
        &self,
        flow: &CrawlFlow,
        wiki_engine: &wiki::Wiki,
        report: &CrawlReport,
        mut prior: super::store::StoredKnownPages,
        run_id: &str,
        authenticated: bool,
    ) -> Result<(), CrawlServiceError> {
        let mut publish_failures = 0;
        let mut published_count = 0;
        let mut known = report.known.clone();
        for page in &report.changed {
            match publish::write_page(
                wiki_engine,
                &flow.id,
                &flow.timezone,
                &page.url,
                &page.html,
                flow.crawl.content_selector.as_deref(),
                &page.content_hash,
                authenticated,
            )
            .await
            {
                Ok(published) => {
                    prior
                        .wiki_paths
                        .insert(page.url.as_str().to_owned(), published.wiki_path);
                    published_count += 1;
                }
                Err(_) => {
                    publish_failures += 1;
                    if let Some(previous) = prior.known.pages.get(page.url.as_str()) {
                        known
                            .pages
                            .insert(page.url.as_str().to_owned(), previous.clone());
                    } else {
                        known.pages.remove(page.url.as_str());
                    }
                }
            }
        }
        self.repository
            .save_known_pages(&flow.id, &known, &prior.wiki_paths, &report.seen)
            .await
            .map_err(map_repository_error)?;

        let (status, stop_reason, error) = if publish_failures > 0 {
            ("finished", "publish_failed", Some("publish_failed"))
        } else {
            match &report.stop {
                StopReason::AuthRequired { .. } => ("needs_login", "auth_required", None),
                StopReason::Cancelled => ("interrupted", "cancelled", None),
                StopReason::Completed => ("finished", "completed", None),
                StopReason::MaxPages => ("finished", "max_pages", None),
            }
        };
        self.finish(
            run_id,
            status,
            stop_reason,
            published_count,
            report.unchanged,
            report.failed.len() + publish_failures,
            error,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn finish(
        &self,
        run_id: &str,
        status: &str,
        stop_reason: &str,
        changed: usize,
        unchanged: usize,
        failed: usize,
        error: Option<&str>,
    ) -> Result<(), CrawlServiceError> {
        self.repository
            .finish_run(
                run_id,
                status,
                stop_reason,
                changed,
                unchanged,
                failed,
                error,
            )
            .await
            .map_err(map_repository_error)
    }
}

fn build_fetcher(
    flow: &CrawlFlow,
    credential: Option<&str>,
    resolver: &dyn SecretResolver,
) -> Result<web_crawl::HttpFetcher, FetcherBuildError> {
    #[cfg(test)]
    {
        fetchers::build_for_tests(flow, credential, resolver)
    }
    #[cfg(not(test))]
    {
        fetchers::build(flow, credential, resolver)
    }
}

fn build_cookie_fetcher(
    flow: &CrawlFlow,
    session: &super::site_auth::SiteSession,
) -> Result<web_crawl::HttpFetcher, CrawlServiceError> {
    #[cfg(test)]
    let fetcher = fetchers::build_with_session_for_tests(flow, session);
    #[cfg(not(test))]
    let fetcher = fetchers::build_with_session(flow, session);
    fetcher.map_err(|_| CrawlServiceError::Unavailable)
}

fn map_auth_error(error: AuthError) -> CrawlServiceError {
    match error {
        AuthError::InvalidImport => CrawlServiceError::InvalidCookieImport,
        AuthError::TooLarge => CrawlServiceError::CookieImportTooLarge,
        AuthError::Unsupported => CrawlServiceError::InvalidFlow,
        AuthError::NeedsHuman
        | AuthError::Storage
        | AuthError::Encryption
        | AuthError::Decryption
        | AuthError::VerificationUnavailable => CrawlServiceError::Unavailable,
    }
}

fn map_repository_error(error: CrawlFlowRepositoryError) -> CrawlServiceError {
    match error {
        CrawlFlowRepositoryError::NotFound => CrawlServiceError::NotFound,
        CrawlFlowRepositoryError::ActiveRun => CrawlServiceError::ActiveRun,
        CrawlFlowRepositoryError::BuiltinImmutable
        | CrawlFlowRepositoryError::BuiltinIdCollision => CrawlServiceError::Conflict,
        CrawlFlowRepositoryError::InvalidFlow => CrawlServiceError::InvalidFlow,
        _ => CrawlServiceError::Storage,
    }
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
