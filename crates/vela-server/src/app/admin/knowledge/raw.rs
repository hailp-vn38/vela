//! Physical folder tree & Raw/Wiki file browser handlers for `/api/admin/knowledge/*`.

use super::{
    blocking, knowledge_unavailable, open_wiki, page_info, sha256_hex, trigger_source_analysis,
    vault_path, wiki_error,
};
use crate::app::{
    AppState,
    admin::{
        Json, Path, Query, Request, Response, State, StatusCode, error, json, json_with_limit,
    },
};
use ::wiki::{Scope, TreeNode, Wiki, WikiError, slugify};
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};

/// Strips the UI space prefix (`raw`, `sources` or `wiki`) from an Admin path, including the
/// bare root folder itself, so `"raw"` and `"raw/notes"` resolve to `""` and `"notes"`.
fn space_relative(path: &str) -> &str {
    let path = path.trim().trim_matches('/');
    for space in ["sources", "raw", "wiki"] {
        if path == space {
            return "";
        }
        if let Some(rest) = path
            .strip_prefix(space)
            .and_then(|rest| rest.strip_prefix('/'))
        {
            return rest;
        }
    }
    path
}

fn verify_expected_sha256(
    wiki: &Wiki,
    normalized_path: &str,
    expected_sha256: Option<&str>,
) -> bool {
    let Some(expected) = expected_sha256.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let Ok(existing) = wiki.files().read(normalized_path) else {
        return true;
    };
    sha256_hex(existing.content.as_bytes()).eq_ignore_ascii_case(expected)
}

/// `sources/<rel>.md` for a Raw path relative to `sources/`.
fn source_path(rel: &str) -> String {
    let rel = rel.trim().trim_matches('/');
    if rel.to_lowercase().ends_with(".md") {
        format!("sources/{rel}")
    } else {
        format!("sources/{rel}.md")
    }
}

fn raw_ui_path(path: &str) -> String {
    path.replacen("sources/", "raw/", 1)
}

#[derive(Deserialize)]
pub(in crate::app::admin) struct RawPathQuery {
    path: String,
}

#[derive(Deserialize)]
pub(in crate::app::admin) struct KnowledgeTreeQuery {
    space: Option<String>,
}

#[derive(Serialize)]
struct FlatTreeNode {
    #[serde(rename = "type")]
    node_type: String,
    space: String,
    path: String,
    name: String,
    editable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    revision: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<String>,
}

fn flatten_tree_nodes(node: &TreeNode, default_space: &str, out: &mut Vec<FlatTreeNode>) {
    for child in &node.children {
        let space = if child.path.starts_with("sources") {
            "raw"
        } else if child.path.starts_with("wiki") {
            "wiki"
        } else {
            default_space
        };
        let ui_path = if space == "raw" && child.path.starts_with("sources/") {
            child.path.replacen("sources/", "raw/", 1)
        } else if space == "raw" && child.path == "sources" {
            "raw".to_string()
        } else {
            child.path.clone()
        };
        let is_dir = child.is_directory;
        out.push(FlatTreeNode {
            node_type: if is_dir {
                "folder".into()
            } else {
                "file".into()
            },
            space: space.into(),
            path: ui_path,
            name: child.name.clone(),
            editable: true,
            id: if !is_dir {
                Some(child.path.clone())
            } else {
                None
            },
            revision: if !is_dir { Some(1) } else { None },
            status: if !is_dir {
                Some("verified".into())
            } else {
                None
            },
        });
        if is_dir {
            flatten_tree_nodes(child, space, out);
        }
    }
}

pub(in crate::app::admin) async fn knowledge_tree(
    State(state): State<AppState>,
    Query(q): Query<KnowledgeTreeQuery>,
    req: Request,
) -> Response {
    let Some(wiki) = open_wiki(&state).await else {
        return knowledge_unavailable(&req);
    };
    if q.space.as_deref() == Some("drafts") {
        return Json(serde_json::json!({ "items": [] })).into_response();
    }
    let (scope, default_space) = match q.space.as_deref() {
        Some("raw" | "sources" | "source") => (Scope::Raw, "raw"),
        Some("wiki") => (Scope::Wiki, "wiki"),
        _ => (Scope::All, "wiki"),
    };
    match blocking(&wiki, move |wiki| wiki.files().tree(scope)).await {
        Ok(tree) => {
            let mut items = Vec::new();
            flatten_tree_nodes(&tree, default_space, &mut items);
            Json(serde_json::json!({
                "items": items,
                "tree": tree,
            }))
            .into_response()
        }
        Err(err) => wiki_error(&req, err),
    }
}

#[derive(Deserialize)]
struct FolderCreatePayload {
    space: String,
    parent_path: String,
    name: String,
}

pub(in crate::app::admin) async fn knowledge_folder_create(
    State(state): State<AppState>,
    req: Request,
) -> Response {
    let (req, input): (_, FolderCreatePayload) = match json(req).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if open_wiki(&state).await.is_none() {
        return knowledge_unavailable(&req);
    }
    let vault_dir = &state.config.wiki.vault_dir;
    let base_dir = match input.space.as_str() {
        "raw" | "sources" => vault_dir.join("sources"),
        "wiki" => vault_dir.join("wiki"),
        _ => return error(&req, StatusCode::BAD_REQUEST, "invalid_arguments"),
    };
    let clean_parent = space_relative(&input.parent_path);
    if clean_parent.split('/').any(|segment| segment == "..") {
        return error(&req, StatusCode::BAD_REQUEST, "invalid_arguments");
    }
    let clean_name = input
        .name
        .split('/')
        .filter(|s| !s.trim().is_empty())
        .map(|s| slugify(s, 64))
        .collect::<Vec<_>>()
        .join("/");
    if clean_name.is_empty() {
        return error(&req, StatusCode::BAD_REQUEST, "invalid_arguments");
    }
    let rel = if clean_parent.is_empty() {
        clean_name.clone()
    } else {
        format!("{clean_parent}/{clean_name}")
    };
    let target = base_dir.join(&rel);
    if let Err(err) = std::fs::create_dir_all(&target) {
        return wiki_error(&req, WikiError::Io(err.to_string()));
    }
    let ui_space = if input.space == "wiki" { "wiki" } else { "raw" };
    (
        StatusCode::CREATED,
        Json(serde_json::json!({
            "type": "folder",
            "space": ui_space,
            "path": format!("{ui_space}/{rel}"),
            "name": clean_name,
            "editable": true,
        })),
    )
        .into_response()
}

#[derive(Deserialize)]
struct RawCreatePayload {
    folder_path: String,
    file_name: String,
    body: String,
}

pub(in crate::app::admin) async fn knowledge_raw_create(
    State(state): State<AppState>,
    req: Request,
) -> Response {
    let (req, input): (_, RawCreatePayload) = match json(req).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let Some(wiki) = open_wiki(&state).await else {
        return knowledge_unavailable(&req);
    };
    let folder = space_relative(&input.folder_path);
    let file_name = input.file_name.trim().trim_matches('/');
    if file_name.is_empty() {
        return error(&req, StatusCode::BAD_REQUEST, "invalid_arguments");
    }
    let rel_path = if folder.is_empty() {
        file_name.to_string()
    } else {
        format!("{folder}/{file_name}")
    };
    let md_path = source_path(&rel_path);
    let body = input.body.clone();
    let written = blocking(&wiki, move |wiki| {
        // Creating never replaces an existing note; edits go through the revision-checked update.
        if wiki.files().exists(&md_path)? {
            return Ok(None);
        }
        wiki.files().write(&md_path, &body, None)?;
        wiki.files().read(&md_path).map(Some)
    })
    .await;
    match written {
        Ok(None) => error(&req, StatusCode::CONFLICT, "file_exists"),
        Ok(Some(page)) => {
            if let Some(ref notify) = state.background.autoflow_notify {
                notify.notify_one();
            }
            (
                StatusCode::CREATED,
                Json(serde_json::json!({
                    "path": raw_ui_path(&page.path),
                    "docid": page_info(&page).docid,
                    "body": input.body,
                    "sha256": sha256_hex(input.body.as_bytes()),
                })),
            )
                .into_response()
        }
        Err(err) => wiki_error(&req, err),
    }
}

/// Tổng dung lượng tối đa của một request upload nhiều file (UI tự chia nhỏ theo ngưỡng này).
pub(in crate::app::admin) const MAX_RAW_BATCH_BODY: usize = 16 * 1024 * 1024;
const MAX_RAW_BATCH_FILES: usize = 200;

#[derive(Deserialize)]
struct RawBatchFile {
    /// Đường dẫn tương đối trong folder đích, có thể lồng nhau (`guide/setup.md`).
    path: String,
    body: String,
}

#[derive(Deserialize)]
struct RawBatchPayload {
    folder_path: String,
    files: Vec<RawBatchFile>,
}

/// Chuẩn hóa đường dẫn tương đối của một file upload; từ chối `..`, đường dẫn rỗng và file
/// không phải Markdown.
fn batch_rel_path(folder: &str, path: &str) -> Option<String> {
    let segments: Vec<&str> = path
        .split(['/', '\\'])
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    if segments.is_empty() || segments.iter().any(|s| *s == ".." || s.starts_with('.')) {
        return None;
    }
    let joined = segments.join("/");
    if !joined.to_lowercase().ends_with(".md") {
        return None;
    }
    Some(if folder.is_empty() {
        joined
    } else {
        format!("{folder}/{joined}")
    })
}

/// Tạo nhiều file nguồn một lần (upload cả folder). File đã tồn tại được bỏ qua, không ghi đè;
/// Auto-Flow chỉ được báo một lần cho cả lô.
pub(in crate::app::admin) async fn knowledge_raw_batch_create(
    State(state): State<AppState>,
    req: Request,
) -> Response {
    let (req, input): (_, RawBatchPayload) = match json_with_limit(req, MAX_RAW_BATCH_BODY).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let Some(wiki) = open_wiki(&state).await else {
        return knowledge_unavailable(&req);
    };
    if input.files.is_empty() || input.files.len() > MAX_RAW_BATCH_FILES {
        return error(&req, StatusCode::BAD_REQUEST, "invalid_arguments");
    }
    let folder = space_relative(&input.folder_path);
    let mut created = Vec::new();
    let mut skipped = Vec::new();
    let mut failed = Vec::new();
    for file in &input.files {
        let Some(rel_path) = batch_rel_path(folder, &file.path) else {
            failed.push(serde_json::json!({ "path": file.path, "error": "invalid_path" }));
            continue;
        };
        let md_path = source_path(&rel_path);
        let body = file.body.clone();
        let written = blocking(&wiki, move |wiki| {
            if wiki.files().exists(&md_path)? {
                return Ok(None);
            }
            wiki.files().write(&md_path, &body, None)?;
            Ok(Some(md_path))
        })
        .await;
        match written {
            Ok(None) => skipped.push(format!("raw/{rel_path}")),
            Ok(Some(path)) => created.push(raw_ui_path(&path)),
            Err(err) => {
                failed.push(serde_json::json!({ "path": file.path, "error": err.to_string() }))
            }
        }
    }
    if !created.is_empty()
        && let Some(ref notify) = state.background.autoflow_notify
    {
        notify.notify_one();
    }
    let status = if created.is_empty() {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    (
        status,
        Json(serde_json::json!({
            "created": created,
            "skipped": skipped,
            "failed": failed,
        })),
    )
        .into_response()
}

pub(in crate::app::admin) async fn knowledge_raw_read(
    State(state): State<AppState>,
    Query(q): Query<RawPathQuery>,
    req: Request,
) -> Response {
    let Some(wiki) = open_wiki(&state).await else {
        return knowledge_unavailable(&req);
    };
    let normalized = q
        .path
        .trim()
        .trim_start_matches('/')
        .replacen("raw/", "sources/", 1);
    // A folder (or the Raw root) is not a note: report it as missing instead of a server error.
    let rel = normalized
        .strip_prefix("sources")
        .unwrap_or(&normalized)
        .trim_matches('/');
    if rel.is_empty() || !rel.to_lowercase().ends_with(".md") {
        return error(&req, StatusCode::NOT_FOUND, "not_found");
    }
    match blocking(&wiki, move |wiki| wiki.files().read(&normalized)).await {
        Ok(page) => Json(serde_json::json!({
            "path": raw_ui_path(&page.path),
            "docid": page_info(&page).docid,
            "body": page.content,
            "sha256": sha256_hex(page.content.as_bytes()),
        }))
        .into_response(),
        Err(err) => wiki_error(&req, err),
    }
}

#[derive(Deserialize)]
struct RawUpdatePayload {
    path: String,
    body: String,
    #[serde(default)]
    expected_sha256: Option<String>,
}

pub(in crate::app::admin) async fn knowledge_raw_update(
    State(state): State<AppState>,
    req: Request,
) -> Response {
    let (req, input): (_, RawUpdatePayload) = match json(req).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let Some(wiki) = open_wiki(&state).await else {
        return knowledge_unavailable(&req);
    };
    let rel_path = input
        .path
        .trim()
        .trim_start_matches('/')
        .trim_start_matches("sources/")
        .trim_start_matches("raw/");
    let normalized = source_path(rel_path);
    let expected = input.expected_sha256.clone();
    let body = input.body.clone();
    let written = blocking(&wiki, move |wiki| {
        if !verify_expected_sha256(wiki, &normalized, expected.as_deref()) {
            return Ok(None);
        }
        wiki.files().write(&normalized, &body, None)?;
        wiki.files().read(&normalized).map(Some)
    })
    .await;
    match written {
        Ok(None) => error(&req, StatusCode::CONFLICT, "revision_conflict"),
        Ok(Some(page)) => Json(serde_json::json!({
            "path": raw_ui_path(&page.path),
            "docid": page_info(&page).docid,
            "body": input.body,
            "sha256": sha256_hex(input.body.as_bytes()),
        }))
        .into_response(),
        Err(err) => wiki_error(&req, err),
    }
}

#[derive(Deserialize)]
struct RawImportPayload {
    path: String,
    #[serde(default)]
    expected_sha256: Option<String>,
    name: String,
    provenance: String,
}

pub(in crate::app::admin) async fn knowledge_raw_import(
    State(state): State<AppState>,
    req: Request,
) -> Response {
    let (req, input): (_, RawImportPayload) = match json(req).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let Some(wiki) = open_wiki(&state).await else {
        return knowledge_unavailable(&req);
    };
    let normalized = input
        .path
        .trim()
        .trim_start_matches('/')
        .replacen("raw/", "sources/", 1);
    let expected = input.expected_sha256.clone();
    let read = blocking(&wiki, move |wiki| {
        if !verify_expected_sha256(wiki, &normalized, expected.as_deref()) {
            return Ok(None);
        }
        wiki.files().read(&normalized).map(Some)
    })
    .await;
    match read {
        Ok(None) => error(&req, StatusCode::CONFLICT, "revision_conflict"),
        Ok(Some(page)) => {
            let info = page_info(&page);
            let mut body = serde_json::json!({
                "id": info.path,
                "docid": info.docid,
                "version": 1,
                "name": input.name,
                "provenance": input.provenance,
                "sha256": sha256_hex(page.content.as_bytes()),
                "size_bytes": info.byte_size,
                "media_type": "text/markdown",
            });
            trigger_source_analysis(&state, &info.path, &mut body).await;
            (StatusCode::CREATED, Json(body)).into_response()
        }
        Err(err) => wiki_error(&req, err),
    }
}

#[derive(Deserialize)]
struct RawMovePayload {
    path: String,
    target_folder_path: String,
    file_name: String,
    #[serde(default)]
    expected_sha256: Option<String>,
}

pub(in crate::app::admin) async fn knowledge_raw_move(
    State(state): State<AppState>,
    req: Request,
) -> Response {
    let (req, input): (_, RawMovePayload) = match json(req).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let Some(wiki) = open_wiki(&state).await else {
        return knowledge_unavailable(&req);
    };
    let from_rel = input
        .path
        .trim()
        .trim_start_matches('/')
        .trim_start_matches("sources/")
        .trim_start_matches("raw/");
    let normalized = source_path(from_rel);
    let target_folder = space_relative(&input.target_folder_path);
    let to_rel = if target_folder.is_empty() {
        input.file_name.trim().to_string()
    } else {
        format!("{target_folder}/{}", input.file_name.trim())
    };
    let to_path = source_path(&to_rel);
    let expected = input.expected_sha256.clone();
    let moved = blocking(&wiki, move |wiki| {
        if !verify_expected_sha256(wiki, &normalized, expected.as_deref()) {
            return Ok(None);
        }
        wiki.files().move_file(&normalized, &to_path)?;
        wiki.files().read(&to_path).map(Some)
    })
    .await;
    match moved {
        Ok(None) => error(&req, StatusCode::CONFLICT, "revision_conflict"),
        Ok(Some(page)) => Json(serde_json::json!({
            "path": raw_ui_path(&page.path),
            "docid": page_info(&page).docid,
            "sha256": page.revision.0,
        }))
        .into_response(),
        Err(err) => wiki_error(&req, err),
    }
}

#[derive(Deserialize)]
struct WikiMovePayload {
    target_folder_path: String,
    file_name: String,
    #[serde(default)]
    expected_revision: Option<i64>,
}

pub(in crate::app::admin) async fn knowledge_page_move(
    State(state): State<AppState>,
    Path(id): Path<String>,
    req: Request,
) -> Response {
    let (req, input): (_, WikiMovePayload) = match json(req).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let Some(wiki) = open_wiki(&state).await else {
        return knowledge_unavailable(&req);
    };
    if let Some(exp) = input.expected_revision
        && exp != 1
    {
        return error(&req, StatusCode::CONFLICT, "revision_conflict");
    }
    let from_path = vault_path(&id);
    let target_folder = input
        .target_folder_path
        .trim()
        .trim_matches('/')
        .trim_start_matches("wiki/");
    let to_rel = if target_folder.is_empty() {
        input.file_name.trim().to_string()
    } else {
        format!("{target_folder}/{}", input.file_name.trim())
    };
    let to_path = vault_path(&to_rel);
    let moved = blocking(&wiki, move |wiki| {
        wiki.files().move_file(&from_path, &to_path)?;
        wiki.files().read(&to_path)
    })
    .await;
    match moved {
        Ok(page) => Json(serde_json::json!({
            "path": page.path,
            "docid": page_info(&page).docid,
        }))
        .into_response(),
        Err(err) => wiki_error(&req, err),
    }
}
