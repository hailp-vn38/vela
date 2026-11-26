use scraper::{Html, Selector};
use url::Url;
use web_crawl::{FetchError, FetchKind, FetchRequest, FetchedPage, PageFetcher};

use crate::services::crawl::{fetchers, flow::VerifySpec};

use super::{super::flow::CrawlFlow, SiteSession};

pub(super) enum Verification {
    Valid,
    Invalid,
    Unavailable,
}

pub(super) async fn verify_session(
    flow: &CrawlFlow,
    session: &SiteSession,
    verify: &VerifySpec,
) -> Verification {
    #[cfg(test)]
    let fetcher = fetchers::build_with_session_for_tests(flow, session);
    #[cfg(not(test))]
    let fetcher = fetchers::build_with_session(flow, session);
    let Ok(fetcher) = fetcher else {
        return Verification::Unavailable;
    };
    let response = fetcher
        .fetch(FetchRequest {
            url: verify.url.clone(),
            kind: FetchKind::Page,
            validators: None,
        })
        .await;
    match response {
        Ok(FetchedPage::Body {
            final_url, html, ..
        }) => {
            if verify
                .not_redirect_to
                .as_ref()
                .is_some_and(|needle| matches_not_redirect_to(&final_url, needle))
            {
                return Verification::Invalid;
            }
            if let Some(selector) = verify.logged_in_selector.as_deref() {
                let Ok(selector) = Selector::parse(selector) else {
                    return Verification::Invalid;
                };
                let document = Html::parse_document(&html);
                if document.select(&selector).next().is_none() {
                    return Verification::Invalid;
                }
            }
            Verification::Valid
        }
        Ok(FetchedPage::NotModified { .. }) => Verification::Unavailable,
        Err(FetchError::Http(401 | 403)) => Verification::Invalid,
        Err(_) => Verification::Unavailable,
    }
}

fn matches_not_redirect_to(final_url: &Url, needle: &str) -> bool {
    if let Ok(expected) = Url::parse(needle) {
        return final_url.origin() == expected.origin()
            && final_url.path().starts_with(expected.path());
    }
    final_url.path().contains(needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn not_redirect_to_matches_path_without_matching_other_url_components() {
        let url = Url::parse("https://forum.example.com/news?next=/login").unwrap();
        assert!(!matches_not_redirect_to(&url, "/login"));
        assert!(matches_not_redirect_to(&url, "/news"));
    }
}
