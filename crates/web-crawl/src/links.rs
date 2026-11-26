use scraper::{Html, Selector};
use url::Url;

pub(crate) fn extract_links(html: &str, final_url: &Url) -> Vec<Url> {
    let document = Html::parse_document(html);
    let base_selector = Selector::parse("base[href]").expect("static selector");
    let link_selector = Selector::parse("a[href]").expect("static selector");
    let base = document
        .select(&base_selector)
        .next()
        .and_then(|element| element.value().attr("href"))
        .and_then(|href| final_url.join(href).ok())
        .unwrap_or_else(|| final_url.clone());

    document
        .select(&link_selector)
        .filter_map(|element| element.value().attr("href"))
        .filter_map(|href| base.join(href).ok())
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .collect()
}
