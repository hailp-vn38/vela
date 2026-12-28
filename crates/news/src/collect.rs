use tokio_util::sync::CancellationToken;

use crate::{
    News, NewsError,
    store::{ArticleInsert, RunStats},
    translate,
};

const TITLE_TRANSLATION_BATCH_SIZE: usize = 20;

pub(crate) async fn collect(
    news: &News,
    cancellation: &CancellationToken,
    stats: &mut RunStats,
) -> Result<bool, NewsError> {
    for source in news.store().enabled_sources()? {
        if cancellation.is_cancelled() {
            return Ok(false);
        }
        let items = tokio::select! {
            _ = cancellation.cancelled() => return Ok(false),
            result = news.feed_client().fetch(&source.rss_url) => result,
        };
        let items = match items {
            Ok(items) => {
                stats.sources_succeeded += 1;
                stats.articles_found += items.len();
                items
            }
            Err(error) => {
                stats.sources_failed += 1;
                stats.errors.push(format!("{}: {error}", source.name));
                continue;
            }
        };
        for item in items {
            if cancellation.is_cancelled() {
                return Ok(false);
            }
            let added = news.store().insert_article_if_absent(ArticleInsert {
                source_id: source.id,
                url: item.url,
                title: item.title,
                translated_title: None,
                translated_language: None,
                summary: item.summary,
                published_at: item.published_at,
                discovered_at: news.now(),
                image_url: item.image_url,
            })?;
            stats.articles_added += usize::from(added);
        }
    }

    if cancellation.is_cancelled() {
        return Ok(false);
    }
    let settings = news.settings()?;
    if settings.llm_enabled
        && let Some(llm) = news.ports().llm.as_ref()
    {
        let pending = news.store().pending_titles(&settings.target_language)?;
        let mut failed_in_a_row = 0;
        for batch in pending.chunks(TITLE_TRANSLATION_BATCH_SIZE) {
            if cancellation.is_cancelled() {
                return Ok(false);
            }
            let translated = tokio::select! {
                _ = cancellation.cancelled() => return Ok(false),
                result = translate::translate_titles(
                    llm.as_ref(),
                    &settings.llm_provider,
                    &settings.target_language,
                    batch,
                ) => result,
            };
            let translated = match translated {
                Ok(translated) => {
                    failed_in_a_row = 0;
                    translated
                }
                Err(error) => {
                    stats.errors.push(format!("title translation: {error}"));
                    // One bad answer costs its own batch; two in a row mean the LLM is down.
                    failed_in_a_row += 1;
                    if failed_in_a_row == 2 {
                        break;
                    }
                    continue;
                }
            };
            for (title, translated) in batch.iter().zip(translated) {
                if cancellation.is_cancelled() {
                    return Ok(false);
                }
                news.store().update_title_translation(
                    title.id,
                    &translated,
                    &settings.target_language,
                )?;
                stats.titles_translated += 1;
            }
        }
    }
    if cancellation.is_cancelled() {
        return Ok(false);
    }
    news.store().prune(news.now())?;
    Ok(true)
}
