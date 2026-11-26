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
    visible_text_in(&Html::parse_document(html), content_selector)
}

/// Collects text in one pass over the content area, skipping script, style and noscript subtrees.
/// The explicit stack keeps the cost linear and bounded on deeply nested markup.
pub(crate) fn visible_text_in(document: &Html, content_selector: Option<&str>) -> String {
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

    let mut words = Vec::new();
    let mut stack = vec![*selected];
    while let Some(node) = stack.pop() {
        match node.value() {
            Node::Element(element) if matches!(element.name(), "script" | "style" | "noscript") => {
                continue;
            }
            Node::Text(text) => words.extend(text.split_whitespace()),
            _ => {}
        }
        stack.extend(node.children().rev());
    }
    words.join(" ")
}

pub(crate) fn content_hash_in(document: &Html, content_selector: Option<&str>) -> [u8; 32] {
    Sha256::digest(visible_text_in(document, content_selector).as_bytes()).into()
}

#[cfg(test)]
#[path = "change/tests.rs"]
mod tests;
