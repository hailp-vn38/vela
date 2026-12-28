//! Fetches article content ahead of reading and summarizes articles in other languages.

use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::{
    News, NewsSettings,
    article_detail::{DETAIL_CACHE_TTL_SECONDS, DetailFetch},
};
use crate::{Llm, NewsError, translate};

const UNAVAILABLE_RETRY: Duration = Duration::from_secs(10 * 60);
const SUMMARY_TIMEOUT: Duration = Duration::from_secs(180);
const MAX_CONSECUTIVE_LLM_ERRORS: usize = 3;

impl News {
    /// Runs one pass at startup, after each collection run and after a settings change.
    pub(super) async fn prefetch_loop(&self, cancellation: &CancellationToken) {
        while !cancellation.is_cancelled() {
            let pages_available = tokio::select! {
                _ = cancellation.cancelled() => return,
                result = self.prefetch() => result.unwrap_or_else(|error| {
                    tracing::warn!(%error, "news prefetch failed");
                    true
                }),
            };
            tokio::select! {
                _ = cancellation.cancelled() => return,
                _ = self.inner.prefetch_notify.notified() => {}
                _ = tokio::time::sleep(UNAVAILABLE_RETRY), if !pages_available => {}
            }
        }
    }

    /// Returns false when the page source was not available, so a later pass should retry.
    async fn prefetch(&self) -> Result<bool, NewsError> {
        let since = self.now().saturating_sub(DETAIL_CACHE_TTL_SECONDS);
        let ids = Mutex::new(self.inner.store.pending_details(since)?.into_iter());
        let unavailable = AtomicBool::new(false);
        let worker = || async {
            while !unavailable.load(Ordering::Relaxed)
                && let Some(id) = next(&ids)
            {
                match self.prefetch_article(id).await {
                    Ok(DetailFetch::Unavailable) => unavailable.store(true, Ordering::Relaxed),
                    Ok(DetailFetch::Cached(_) | DetailFetch::Failed) => {}
                    // Retention may delete an article while it waits in the queue.
                    Err(NewsError::NotFound(_)) => {}
                    Err(error) => {
                        tracing::warn!(article_id = id, %error, "news article prefetch failed");
                    }
                }
            }
        };
        // Two at a time leaves browser sessions free for an article the user opens meanwhile.
        tokio::join!(worker(), worker());

        let settings = self.settings()?;
        if settings.llm_enabled
            && let Some(llm) = self.inner.ports.llm.as_deref()
        {
            self.summarize_pending(llm, &settings).await?;
        }
        Ok(!unavailable.into_inner())
    }

    async fn prefetch_article(&self, id: i64) -> Result<DetailFetch, NewsError> {
        let lock = self.article_lock(id);
        let _guard = lock.lock().await;
        let metadata = self.article_metadata(id, &self.settings()?)?;
        self.fetch_detail(id, &metadata).await
    }

    async fn summarize_pending(
        &self,
        llm: &dyn Llm,
        settings: &NewsSettings,
    ) -> Result<(), NewsError> {
        let ids = self
            .inner
            .store
            .pending_summaries(&settings.target_language)?;
        let ids = Mutex::new(ids.into_iter());
        let errors = AtomicUsize::new(0);
        let worker = || async {
            while errors.load(Ordering::Relaxed) < MAX_CONSECUTIVE_LLM_ERRORS
                && let Some(id) = next(&ids)
            {
                match self.summarize(id, llm, settings).await {
                    Ok(()) => errors.store(0, Ordering::Relaxed),
                    Err(error) => {
                        errors.fetch_add(1, Ordering::Relaxed);
                        tracing::warn!(article_id = id, error, "news article summary failed");
                    }
                }
            }
        };
        tokio::join!(worker(), worker());
        Ok(())
    }

    async fn summarize(
        &self,
        id: i64,
        llm: &dyn Llm,
        settings: &NewsSettings,
    ) -> Result<(), String> {
        let store = &self.inner.store;
        let Some(cached) = store
            .article_detail_cache(id)
            .map_err(|error| error.to_string())?
        else {
            return Ok(());
        };
        let summary = tokio::time::timeout(
            SUMMARY_TIMEOUT,
            translate::summarize_article(
                llm,
                &settings.llm_provider,
                &settings.target_language,
                &cached.markdown,
            ),
        )
        .await
        .map_err(|_| "summary timed out".to_owned())?
        .map_err(|error| error.to_string())?;
        store
            .save_ai_summary(id, &summary, &settings.target_language)
            .map_err(|error| error.to_string())
    }
}

fn next(ids: &Mutex<std::vec::IntoIter<i64>>) -> Option<i64> {
    ids.lock().expect("news prefetch queue poisoned").next()
}
