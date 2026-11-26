use std::collections::BTreeMap;

use scraper::{Html, Node, Selector};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

use crate::normalize_url;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Validators {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct KnownPage {
    pub validators: Validators,
    pub content_hash: [u8; 32],
    pub links: Vec<Url>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct KnownPages {
    pub pages: BTreeMap<String, KnownPage>,
}

impl KnownPages {
    pub fn get(&self, url: &Url) -> Option<&KnownPage> {
        self.pages.get(normalize_url(url).as_str())
    }
}

pub(crate) fn visible_text(html: &str, content_selector: Option<&str>) -> String {
    let document = Html::parse_document(html);
    let selected = content_selector
        .and_then(|selector| Selector::parse(selector).ok())
        .and_then(|selector| document.select(&selector).next())
        .or_else(|| {
            ["main", "article", "body"]
                .into_iter()
                .filter_map(|selector| Selector::parse(selector).ok())
                .find_map(|selector| document.select(&selector).next())
        })
        .unwrap_or_else(|| document.root_element());

    selected
        .descendants()
        .filter_map(|node| {
            let text = node.value().as_text()?;
            let inside_hidden_element = node.ancestors().any(|ancestor| {
                ancestor.value().as_element().is_some_and(|element| {
                    matches!(element.name(), "script" | "style" | "noscript")
                })
            });
            (!inside_hidden_element).then_some(&**text)
        })
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn content_hash(html: &str, content_selector: Option<&str>) -> [u8; 32] {
    Sha256::digest(visible_text(html, content_selector).as_bytes()).into()
}

#[cfg(test)]
mod tests {
    use super::visible_text;

    #[test]
    fn visible_text_uses_the_first_matching_content_area_and_skips_non_content_elements() {
        let text = visible_text(
            concat!(
                "<head><title>outside</title></head>",
                "<main> visible <b>words</b> <script>secret()</script>",
                "<style>.hidden{}</style><noscript>fallback</noscript></main>",
                "<article>lower priority</article>"
            ),
            None,
        );

        assert_eq!(text, "visible words");
    }
}
