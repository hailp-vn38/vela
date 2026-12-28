use super::pages::collect_markdown;
use super::{
    PageInfo, blocking, knowledge_unavailable, open_wiki, page_info, trigger_source_analysis,
    vault_path, wiki_error, *,
};
use ::wiki::{Scope, WriteTopicSource, slugify};
use serde::Deserialize;

fn source_json(info: &PageInfo) -> Value {
    serde_json::json!({
        "id": info.path,
        "docid": info.docid,
        "version": 1,
        "name": info.title,
        "provenance": info.path,
        "sha256": info.sha256,
        "size_bytes": info.byte_size,
        "media_type": "text/markdown",
        "rel_path": info.path,
    })
}

pub(in crate::app::admin) async fn knowledge_sources(
    State(state): State<AppState>,
    req: Request,
) -> Response {
    let Some(wiki) = open_wiki(&state).await else {
        return knowledge_unavailable(&req);
    };
    let items = blocking(&wiki, |wiki| {
        let mut paths = Vec::new();
        collect_markdown(&wiki.files().tree(Scope::Raw)?, &mut paths);
        paths.sort();
        Ok(paths
            .into_iter()
            .filter_map(|path| wiki.files().read(&path).ok())
            .map(|page| source_json(&page_info(&page)))
            .collect::<Vec<Value>>())
    })
    .await;
    match items {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(err) => wiki_error(&req, err),
    }
}

#[derive(Deserialize)]
pub(in crate::app::admin) struct SourceImportPayload {
    pub name: String,
    pub content: String,
    #[serde(default)]
    pub provenance: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub topic: Option<String>,
}

pub(in crate::app::admin) async fn knowledge_import_source(
    State(state): State<AppState>,
    req: Request,
) -> Response {
    let (req, input): (_, SourceImportPayload) = match json(req).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let Some(wiki) = open_wiki(&state).await else {
        return knowledge_unavailable(&req);
    };
    if input.name.trim().is_empty() || input.content.trim().is_empty() {
        return error(&req, StatusCode::BAD_REQUEST, "invalid_arguments");
    }
    let domain = input.domain.unwrap_or_else(|| "general".into());
    let topic = input.topic.unwrap_or_else(|| "notes".into());
    let mut header_bullets = Vec::new();
    if let Some(ref prov) = input.provenance {
        header_bullets.push(("Provenance".to_string(), prov.clone()));
    }
    let write_req = WriteTopicSource {
        topic_folder: format!("{domain}/{topic}"),
        file_stem: Some(slugify(&input.name, 64)),
        title: input.name.clone(),
        raw_body: input.content.clone(),
        body_heading: Some("Raw Content".into()),
        tags: Vec::new(),
        extra_frontmatter: Vec::new(),
        header_bullets,
        preview_chars: Some(400),
    };
    let saved = blocking(&wiki, move |wiki| {
        let saved = wiki.files().write_new_topic_source(write_req)?;
        let page = wiki.files().read(&saved.path)?;
        Ok((saved, page))
    })
    .await;
    match saved {
        Ok((saved, page)) => {
            let info = page_info(&page);
            let mut body = serde_json::json!({
                "id": info.path,
                "docid": info.docid,
                "version": 1,
                "name": info.title,
                "provenance": input.provenance.unwrap_or_else(|| info.path.clone()),
                "sha256": info.sha256,
                "size_bytes": info.byte_size,
                "media_type": "text/markdown",
                "rel_path": info.path,
                "expected_wiki_path": saved.expected_wiki_path,
            });
            trigger_source_analysis(&state, &info.path, &mut body).await;
            (StatusCode::CREATED, Json(body)).into_response()
        }
        Err(err) => wiki_error(&req, err),
    }
}

pub(in crate::app::admin) async fn knowledge_read_source(
    State(state): State<AppState>,
    Path(id): Path<String>,
    req: Request,
) -> Response {
    let Some(wiki) = open_wiki(&state).await else {
        return knowledge_unavailable(&req);
    };
    let path = vault_path(&id);
    match blocking(&wiki, move |wiki| wiki.files().read(&path)).await {
        Ok(page) => {
            let info = page_info(&page);
            Json(serde_json::json!({
                "text": page.content,
                "info": {
                    "rel_path": info.path,
                    "docid": info.docid,
                    "title": info.title,
                    "content_hash": info.sha256,
                    "byte_size": info.byte_size,
                    "tags": info.tags,
                    "metadata": info.metadata,
                },
            }))
            .into_response()
        }
        Err(err) => wiki_error(&req, err),
    }
}

pub(in crate::app::admin) async fn knowledge_chart_read(
    State(state): State<AppState>,
    Path(path): Path<String>,
    req: Request,
) -> Response {
    if open_wiki(&state).await.is_none() {
        return knowledge_unavailable(&req);
    }
    let vault_dir = &state.config.wiki.vault_dir;
    match crate::services::task_flow::read_chart_json_for_admin(vault_dir, &path) {
        Ok(doc) => Json(doc).into_response(),
        Err(err) => match err.code() {
            "chart_not_found" => error(&req, StatusCode::NOT_FOUND, "not_found"),
            "invalid_chart_path" => error(&req, StatusCode::BAD_REQUEST, "invalid_path"),
            _ => error(&req, StatusCode::BAD_REQUEST, err.code()),
        },
    }
}
