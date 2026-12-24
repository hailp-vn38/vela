use super::{
    PageInfo, blocking, format_wiki_markdown, knowledge_unavailable, open_wiki, page_info,
    vault_path, wiki_error, *,
};
use ::wiki::{
    Hit, Page, Revision, Scope, SearchMode, SearchQuery as WikiQuery, fold_vietnamese, slugify,
};
use serde::Deserialize;

#[derive(Default, Deserialize)]
pub(in crate::app::admin) struct SearchQuery {
    pub(super) q: Option<String>,
    pub(super) limit: Option<i64>,
    #[serde(default)]
    pub(super) space: Option<String>,
    #[serde(default)]
    pub(super) mode: Option<String>,
}

#[derive(Deserialize)]
pub(in crate::app::admin) struct PageLines {
    pub(super) from_line: Option<usize>,
    pub(super) max_lines: Option<usize>,
}

#[derive(Clone, Copy)]
enum BrowserSpaceParam {
    Wiki,
    Raw,
}

impl BrowserSpaceParam {
    fn parse(raw: Option<&str>) -> Option<Self> {
        match raw.map(str::trim).filter(|s| !s.is_empty()) {
            None | Some("wiki") => Some(Self::Wiki),
            Some("raw") => Some(Self::Raw),
            Some(_) => None,
        }
    }

    fn from_path(path: &str) -> Self {
        if path.starts_with("sources/") {
            Self::Raw
        } else {
            Self::Wiki
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Wiki => "wiki",
            Self::Raw => "raw",
        }
    }

    fn scope(self) -> Scope {
        match self {
            Self::Wiki => Scope::Wiki,
            Self::Raw => Scope::Raw,
        }
    }

    fn ui_path(self, rel_path: &str) -> String {
        match self {
            Self::Wiki => rel_path.to_owned(),
            Self::Raw => rel_path.replacen("sources/", "raw/", 1),
        }
    }
}

#[derive(Clone, Copy)]
enum SearchModeParam {
    Hybrid,
    Lex,
    Vec,
}

impl SearchModeParam {
    fn parse(raw: Option<&str>) -> Option<Self> {
        match raw.map(str::trim).filter(|s| !s.is_empty()) {
            Some("hybrid") => Some(Self::Hybrid),
            None | Some("lex") => Some(Self::Lex),
            Some("vec") => Some(Self::Vec),
            Some(_) => None,
        }
    }

    fn mode(self) -> SearchMode {
        match self {
            Self::Hybrid => SearchMode::Hybrid,
            Self::Lex => SearchMode::Lex,
            Self::Vec => SearchMode::Vec,
        }
    }
}

/// First line holding every query word (accents ignored), else the first holding any of them.
fn match_line(content: &str, query: &str) -> Option<usize> {
    let fold = |text: &str| {
        text.chars()
            .map(fold_vietnamese)
            .collect::<String>()
            .to_lowercase()
    };
    let words: Vec<String> = query.split_whitespace().map(fold).collect();
    let lines: Vec<String> = content.lines().map(fold).collect();
    lines
        .iter()
        .position(|line| words.iter().all(|word| line.contains(word.as_str())))
        .or_else(|| {
            lines
                .iter()
                .position(|line| words.iter().any(|word| line.contains(word.as_str())))
        })
        .map(|index| index + 1)
}

fn base_page_item_json(info: &PageInfo, source_ref: impl Into<Value>, excerpt: &str) -> Value {
    let space = BrowserSpaceParam::from_path(&info.path);
    serde_json::json!({
        "id": info.path,
        "docid": info.docid,
        "space": space.as_str(),
        "path": space.ui_path(&info.path),
        "title": info.title,
        "revision": 1,
        "status": "verified",
        "source_ref": source_ref.into(),
        "excerpt": excerpt,
        "relative_path": info.path,
    })
}

fn search_items(
    wiki: &::wiki::Wiki,
    query: &str,
    space: BrowserSpaceParam,
    mode: SearchModeParam,
    limit: usize,
) -> Result<Vec<Value>, ::wiki::WikiError> {
    let mut request = WikiQuery::new(query);
    request.limit = limit;
    request.scope = space.scope();
    let hits: Vec<Hit> = wiki.search().run(&request, mode.mode())?;
    Ok(hits
        .into_iter()
        .map(|hit| {
            let page = wiki.files().read(&hit.path).ok();
            let info = page.as_ref().map(page_info);
            let mut json = match &info {
                Some(info) => {
                    base_page_item_json(info, format!("qmd://{}", hit.path), &hit.snippet)
                }
                None => serde_json::json!({
                    "id": hit.path,
                    "space": BrowserSpaceParam::from_path(&hit.path).as_str(),
                    "path": BrowserSpaceParam::from_path(&hit.path).ui_path(&hit.path),
                    "title": hit.title,
                    "revision": 1,
                    "status": "verified",
                    "excerpt": hit.snippet,
                    "relative_path": hit.path,
                }),
            };
            if let Some(obj) = json.as_object_mut() {
                obj.insert("score".to_owned(), serde_json::json!(hit.score));
                obj.insert(
                    "match_line".to_owned(),
                    serde_json::json!(
                        page.as_ref()
                            .and_then(|page| match_line(&page.content, query))
                    ),
                );
            }
            json
        })
        .collect())
}

fn list_items(
    wiki: &::wiki::Wiki,
    space: BrowserSpaceParam,
    limit: usize,
) -> Result<Vec<Value>, ::wiki::WikiError> {
    // A file removed between the index sync and the read is skipped; ask for more paths so
    // the list still holds `limit` pages while the vault has them.
    let mut wanted = limit;
    let pages = loop {
        let paths = wiki.list_paths(space.scope(), wanted)?;
        let exhausted = paths.len() < wanted;
        let pages: Vec<_> = paths
            .iter()
            .filter_map(|path| wiki.files().read(path).ok())
            .take(limit)
            .collect();
        if pages.len() == limit || exhausted {
            break pages;
        }
        wanted += limit - pages.len();
    };
    Ok(pages
        .into_iter()
        .map(|page| {
            let info = page_info(&page);
            let excerpt: String = page.content.chars().take(240).collect();
            base_page_item_json(&info, info.source_ref.clone(), &excerpt)
        })
        .collect())
}

pub(super) fn collect_markdown(node: &::wiki::TreeNode, out: &mut Vec<String>) {
    if !node.is_directory {
        if node.path.to_lowercase().ends_with(".md") {
            out.push(node.path.clone());
        }
        return;
    }
    for child in &node.children {
        collect_markdown(child, out);
    }
}

pub(in crate::app::admin) async fn knowledge_search(
    State(state): State<AppState>,
    Query(q): Query<SearchQuery>,
    req: Request,
) -> Response {
    let Some(space) = BrowserSpaceParam::parse(q.space.as_deref()) else {
        return error(&req, StatusCode::BAD_REQUEST, "invalid_arguments");
    };
    let Some(mode) = SearchModeParam::parse(q.mode.as_deref()) else {
        return error(&req, StatusCode::BAD_REQUEST, "invalid_arguments");
    };
    let Some(wiki) = open_wiki(&state).await else {
        return knowledge_unavailable(&req);
    };
    let limit = q.limit.unwrap_or(50).clamp(1, 200) as usize;
    let query =
        q.q.as_deref()
            .map(str::trim)
            .filter(|query| !query.is_empty())
            .map(str::to_owned);
    let items = blocking(&wiki, move |wiki| match query {
        Some(query) => search_items(wiki, &query, space, mode, limit),
        None => list_items(wiki, space, limit),
    })
    .await;
    match items {
        Ok(items) => Json(serde_json::json!({
            "items": items,
            "next_cursor": Value::Null,
        }))
        .into_response(),
        Err(err) => wiki_error(&req, err),
    }
}

/// The `from_line`/`max_lines` window of `content`, 1-indexed.
fn line_window(content: &str, lines: &PageLines) -> String {
    if lines.from_line.is_none() && lines.max_lines.is_none() {
        return content.to_owned();
    }
    let skip = lines.from_line.unwrap_or(1).saturating_sub(1);
    content
        .lines()
        .skip(skip)
        .take(lines.max_lines.unwrap_or(usize::MAX))
        .collect::<Vec<_>>()
        .join("\n")
}

pub(in crate::app::admin) async fn knowledge_read(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(lines): Query<PageLines>,
    req: Request,
) -> Response {
    let Some(wiki) = open_wiki(&state).await else {
        return knowledge_unavailable(&req);
    };
    let path = vault_path(&id);
    match blocking(&wiki, move |wiki| wiki.files().read(&path)).await {
        Ok(page) => {
            let info = page_info(&page);
            let content = line_window(&page.content, &lines);
            Json(serde_json::json!({
                "id": info.path,
                "docid": info.docid,
                "title": info.title,
                "body": content,
                "content": content,
                "revision": info.sha256,
                "status": "verified",
                "source_ref": info.source_ref,
                "relative_path": info.path,
                "virtual_uri": format!("qmd://{}", info.path),
                "tags": info.tags,
                "metadata": info.metadata,
            }))
            .into_response()
        }
        Err(err) => wiki_error(&req, err),
    }
}

#[derive(Deserialize)]
struct WikiWritePayload {
    /// Required to create a page. An update stores the edited Markdown, frontmatter included.
    #[serde(default)]
    title: Option<String>,
    body: String,
    /// The `revision` the editor read. Without it the page must not exist yet.
    #[serde(default)]
    expected_revision: Option<String>,
    #[serde(default)]
    source_ref: Option<String>,
    #[serde(default)]
    folder_path: Option<String>,
    #[serde(default)]
    file_name: Option<String>,
}

/// Creates a page, or replaces the revision the editor read, and returns it as stored.
/// `Files` keeps `wiki/index.md` in step.
fn write_and_read(
    wiki: &::wiki::Wiki,
    path: &str,
    markdown: &str,
    expected: Option<Revision>,
) -> Result<Page, ::wiki::WikiError> {
    match expected {
        Some(revision) => wiki.files().write(path, markdown, Some(&revision))?,
        None => wiki.files().create(path, markdown)?,
    };
    wiki.files().read(path)
}

fn written_json(page: &Page) -> Value {
    let info = page_info(page);
    serde_json::json!({
        "id": info.path,
        "docid": info.docid,
        "title": info.title,
        "body": page.content,
        "revision": info.sha256,
        "status": "verified",
        "source_ref": info.source_ref,
        "relative_path": info.path,
    })
}

pub(in crate::app::admin) async fn knowledge_create(
    State(state): State<AppState>,
    req: Request,
) -> Response {
    let (req, input): (_, WikiWritePayload) = match json(req).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let Some(wiki) = open_wiki(&state).await else {
        return knowledge_unavailable(&req);
    };
    let Some(title) = input.title.filter(|title| !title.trim().is_empty()) else {
        return error(&req, StatusCode::BAD_REQUEST, "invalid_arguments");
    };
    let file_stem = input
        .file_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| slugify(s, 64))
        .unwrap_or_else(|| slugify(&title, 64));
    let folder = input
        .folder_path
        .as_deref()
        .map(|f| f.trim().trim_matches('/').trim_start_matches("wiki/"))
        .filter(|f| !f.is_empty())
        .unwrap_or("concepts");
    let path = format!("wiki/{folder}/{file_stem}.md");
    let markdown = format_wiki_markdown(&title, &input.body, input.source_ref.as_deref());
    match blocking(&wiki, move |wiki| {
        write_and_read(wiki, &path, &markdown, None)
    })
    .await
    {
        Ok(page) => (StatusCode::CREATED, Json(written_json(&page))).into_response(),
        Err(err) => wiki_error(&req, err),
    }
}

pub(in crate::app::admin) async fn knowledge_update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    req: Request,
) -> Response {
    let (req, input): (_, WikiWritePayload) = match json(req).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let Some(wiki) = open_wiki(&state).await else {
        return knowledge_unavailable(&req);
    };
    let path = vault_path(&id);
    let markdown = match input.title.filter(|title| !title.trim().is_empty()) {
        Some(title) => format_wiki_markdown(&title, &input.body, input.source_ref.as_deref()),
        None => crate::tools::knowledge_mcp::normalize_wiki_markdown_tables(&input.body),
    };
    let expected = input.expected_revision.map(Revision);
    match blocking(&wiki, move |wiki| {
        write_and_read(wiki, &path, &markdown, expected)
    })
    .await
    {
        Ok(page) => Json(written_json(&page)).into_response(),
        Err(err) => wiki_error(&req, err),
    }
}

pub(in crate::app::admin) async fn knowledge_publish(
    State(state): State<AppState>,
    Path(id): Path<String>,
    req: Request,
) -> Response {
    let Some(wiki) = open_wiki(&state).await else {
        return knowledge_unavailable(&req);
    };
    let path = vault_path(&id);
    match blocking(&wiki, move |wiki| wiki.files().read(&path)).await {
        Ok(page) => Json(written_json(&page)).into_response(),
        Err(err) => wiki_error(&req, err),
    }
}
