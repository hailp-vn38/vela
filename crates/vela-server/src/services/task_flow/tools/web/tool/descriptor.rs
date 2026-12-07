//! JSON descriptors of the six HTML tools.

use orchestrator::{ToolDescriptor, ToolEffect};
use serde_json::json;

use super::HtmlToolKind;

pub(super) fn descriptor(kind: HtmlToolKind) -> ToolDescriptor {
    let url_prop = json!({"type": "string", "description": "http(s) URL of the web page"});
    match kind {
        HtmlToolKind::FetchHtml => ToolDescriptor {
            name: "fetch_html".into(),
            description: "Fetch raw HTML from an http(s) URL, cache it in memory for subsequent HTML tools, and return a structural overview of the page (including article_tag_count to distinguish single articles from category/listing pages).".into(),
            input_schema: json!({
                "type": "object",
                "properties": {"url": url_prop},
                "required": ["url"],
                "additionalProperties": false
            }),
            effect: ToolEffect::ReadOnly,
        },
        HtmlToolKind::ExtractMetadata => ToolDescriptor {
            name: "html_extract_metadata".into(),
            description: "Extract metadata from the HTML page at URL: <title>, meta description, OpenGraph tags, canonical URL, published date, author, and JSON-LD NewsArticle fields.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {"url": url_prop},
                "required": ["url"],
                "additionalProperties": false
            }),
            effect: ToolEffect::ReadOnly,
        },
        HtmlToolKind::ExtractArticle => ToolDescriptor {
            name: "html_extract_article".into(),
            description: "Extract the main readable article content (title, sapo/lead, headings, paragraphs, bullet points, and content images) from a single article HTML page.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {"url": url_prop},
                "required": ["url"],
                "additionalProperties": false
            }),
            effect: ToolEffect::ReadOnly,
        },
        HtmlToolKind::ExtractFeed => ToolDescriptor {
            name: "html_extract_feed".into(),
            description: "Extract a list of news/article cards ({title, url, snippet}) from a category or listing page (e.g. https://vnexpress.net/thoi-su). Use the returned article URLs with fetch_html + html_extract_article to read each article's full detail.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "url": url_prop,
                    "limit": {
                        "type": "integer",
                        "description": "Maximum number of news items to return (1..=30, default 10)"
                    }
                },
                "required": ["url"],
                "additionalProperties": false
            }),
            effect: ToolEffect::ReadOnly,
        },
        HtmlToolKind::ExtractLinks => ToolDescriptor {
            name: "html_extract_links".into(),
            description: "Extract hyperlinks (<a href>) with anchor text from the article body or the entire HTML page. Useful for finding related articles on the same topic.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "url": url_prop,
                    "scope": {
                        "type": "string",
                        "enum": ["article", "all"],
                        "description": "Where to extract links from: 'article' (main content region) or 'all' (whole page)"
                    },
                    "limit": {
                        "type": "integer",
                        "description": "Maximum number of links to return (1..=30)"
                    }
                },
                "required": ["url"],
                "additionalProperties": false
            }),
            effect: ToolEffect::ReadOnly,
        },
        HtmlToolKind::SelectElements => ToolDescriptor {
            name: "html_select_elements".into(),
            description: "Select HTML elements by tag name (e.g. 'h1', 'h2', 'p', 'article', 'div') and optional attribute substring filter, returning their cleaned text content.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "url": url_prop,
                    "tag": {
                        "type": "string",
                        "description": "HTML tag name to extract, e.g. h1, h2, p, article, div"
                    },
                    "attr_contains": {
                        "type": "string",
                        "description": "Optional substring that the opening tag attributes must contain (e.g. id or class name)"
                    },
                    "limit": {
                        "type": "integer",
                        "description": "Maximum number of matching elements to return (1..=30)"
                    }
                },
                "required": ["url", "tag"],
                "additionalProperties": false
            }),
            effect: ToolEffect::ReadOnly,
        },
    }
}
