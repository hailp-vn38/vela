//! Admin routes for firmware releases and the release each Device should run.
use super::*;
use crate::database::{Database, DatabaseError, device_firmware::DeviceFirmware};
use crate::services::firmware::{
    ArtifactKind, FirmwareStore, MAX_ARTIFACT_BYTES, Release, UploadError, unsuitable, valid_name,
};
use axum::routing::{get, put};
use futures_util::StreamExt;
use std::sync::Arc;
use tokio::io::AsyncWriteExt;

pub(super) fn routes() -> axum::Router<AppState> {
    axum::Router::new()
        .route("/firmware/releases", get(list_releases))
        .route(
            "/firmware/releases/{id}",
            axum::routing::delete(delete_release),
        )
        .route("/firmware/releases/{id}/files/{kind}", get(release_file))
        .route(
            "/firmware/uploads/{id}/artifacts/{file}",
            put(upload_artifact),
        )
        .route("/firmware/devices", get(list_devices))
        .route(
            "/devices/{device_id}/firmware",
            get(get_device).put(choose_release).delete(cancel_update),
        )
}

struct Firmware<'a> {
    store: &'a Arc<FirmwareStore>,
    database: &'a Database,
}

#[allow(clippy::result_large_err)] // The error is the HTTP response itself, returned once.
fn firmware<'a>(state: &'a AppState, request: &Request) -> Result<Firmware<'a>, Response> {
    match (state.devices.firmware.as_ref(), state.database.as_deref()) {
        (Some(store), Some(database)) => Ok(Firmware { store, database }),
        _ => Err(error(
            request,
            StatusCode::SERVICE_UNAVAILABLE,
            "firmware_unavailable",
        )),
    }
}

fn database_error(request: &Request, cause: &DatabaseError) -> Response {
    let code = match cause {
        DatabaseError::Busy => "database_busy",
        _ => "database_unavailable",
    };
    error(request, StatusCode::SERVICE_UNAVAILABLE, code)
}

async fn list_releases(State(state): State<AppState>, request: Request) -> Response {
    let Firmware { store, database } = match firmware(&state, &request) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let devices = match database.list_device_firmware().await {
        Ok(devices) => devices,
        Err(cause) => return database_error(&request, &cause),
    };
    let mut releases = store.list();
    releases.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(a.id.cmp(&b.id)));
    let items: Vec<Value> = releases
        .iter()
        .map(|release| {
            let mut value = serde_json::to_value(release).expect("release is serializable");
            value["devices_running"] = devices
                .iter()
                .filter(|device| device.build_id.as_deref() == Some(&release.build_id))
                .count()
                .into();
            value["devices_pending"] = devices
                .iter()
                .filter(|device| pending(device, &release.id))
                .count()
                .into();
            value
        })
        .collect();
    Json(serde_json::json!({ "items": items })).into_response()
}

fn pending(device: &DeviceFirmware, release_id: &str) -> bool {
    device.release_id.as_deref() == Some(release_id) && device.ticket.is_some()
}

async fn delete_release(
    State(state): State<AppState>,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let Firmware { store, database } = match firmware(&state, &request) {
        Ok(value) => value,
        Err(response) => return response,
    };
    match database.list_device_firmware().await {
        Ok(devices) if devices.iter().any(|device| pending(device, &id)) => {
            return error(&request, StatusCode::CONFLICT, "firmware_release_in_use");
        }
        Ok(_) => {}
        Err(cause) => return database_error(&request, &cause),
    }
    let store = Arc::clone(store);
    let removed = tokio::task::spawn_blocking(move || store.remove(&id)).await;
    match removed {
        Ok(Ok(true)) => {}
        Ok(Ok(false)) => return error(&request, StatusCode::NOT_FOUND, "not_found"),
        _ => return storage_error(&request),
    }
    if let Err(cause) = database
        .audit_firmware_release(super::id(&request), "delete")
        .await
    {
        return database_error(&request, &cause);
    }
    StatusCode::NO_CONTENT.into_response()
}

fn storage_error(request: &Request) -> Response {
    error(
        request,
        StatusCode::INTERNAL_SERVER_ERROR,
        "firmware_storage_failed",
    )
}

async fn release_file(
    State(state): State<AppState>,
    Path((id, kind)): Path<(String, String)>,
    request: Request,
) -> Response {
    let store = match firmware(&state, &request) {
        Ok(value) => value.store,
        Err(response) => return response,
    };
    let found = store
        .get(&id)
        .zip(ArtifactKind::parse(&kind))
        .filter(|(release, kind)| release.artifact(*kind).is_some());
    let Some((release, kind)) = found else {
        return error(&request, StatusCode::NOT_FOUND, "not_found");
    };
    match tokio::fs::read(store.artifact_path(&release, kind)).await {
        Ok(bytes) => {
            let disposition = format!(
                "attachment; filename=\"{}-{}.bin\"",
                release.id,
                kind.as_str()
            );
            (
                [
                    (header::CONTENT_TYPE, "application/octet-stream".to_owned()),
                    (header::CONTENT_DISPOSITION, disposition),
                ],
                bytes,
            )
                .into_response()
        }
        Err(_) => storage_error(&request),
    }
}

/// Stores one file of an upload. `manifest.json` comes last and turns the upload into a release;
/// this is the protocol the firmware builder container already speaks.
async fn upload_artifact(
    State(state): State<AppState>,
    Path((upload_id, file)): Path<(String, String)>,
    request: Request,
) -> Response {
    let Firmware { store, database } = match firmware(&state, &request) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !valid_name(&upload_id) || !valid_name(&file) {
        return error(&request, StatusCode::BAD_REQUEST, "validation_failed");
    }
    let is_manifest = file == "manifest.json";
    let limit = if is_manifest {
        MAX_BODY
    } else {
        MAX_ARTIFACT_BYTES
    };
    let (parts, body) = request.into_parts();
    let path = store.upload_path(&upload_id, &file);
    let written = write_body(body, &path, limit).await;
    if written.is_err() {
        let _ = tokio::fs::remove_file(&path).await;
    }
    let request = Request::from_parts(parts, Body::empty());
    match written {
        Ok(()) => {}
        Err(WriteError::TooLarge) => {
            return error(&request, StatusCode::PAYLOAD_TOO_LARGE, "request_too_large");
        }
        Err(WriteError::Interrupted) => {
            return error(&request, StatusCode::BAD_REQUEST, "upload_interrupted");
        }
        Err(WriteError::Io) => return storage_error(&request),
    }
    if !is_manifest {
        return StatusCode::NO_CONTENT.into_response();
    }
    let store = Arc::clone(store);
    let release: Release =
        match tokio::task::spawn_blocking(move || store.publish(&upload_id, now())).await {
            Ok(Ok(release)) => release,
            Ok(Err(cause)) => return upload_error(&request, &cause),
            Err(_) => return storage_error(&request),
        };
    if let Err(cause) = database
        .audit_firmware_release(super::id(&request), "create")
        .await
    {
        return database_error(&request, &cause);
    }
    (StatusCode::CREATED, Json(release)).into_response()
}

fn upload_error(request: &Request, cause: &UploadError) -> Response {
    let code = match cause {
        UploadError::Manifest => "firmware_manifest_invalid",
        UploadError::FileMissing => "firmware_file_missing",
        UploadError::Checksum => "firmware_checksum_mismatch",
        UploadError::Image => "firmware_image_invalid",
        UploadError::Io(cause) => {
            tracing::warn!(event = "firmware_publish_failed", %cause, "could not store a firmware release");
            return storage_error(request);
        }
    };
    error(request, StatusCode::UNPROCESSABLE_ENTITY, code)
}

enum WriteError {
    TooLarge,
    Interrupted,
    Io,
}

impl From<std::io::Error> for WriteError {
    fn from(_: std::io::Error) -> Self {
        Self::Io
    }
}

async fn write_body(body: Body, path: &std::path::Path, limit: usize) -> Result<(), WriteError> {
    if let Some(directory) = path.parent() {
        tokio::fs::create_dir_all(directory).await?;
    }
    let mut file = tokio::fs::File::create(path).await?;
    let mut body = body.into_data_stream();
    let mut size = 0;
    while let Some(chunk) = body.next().await {
        let chunk = chunk.map_err(|_| WriteError::Interrupted)?;
        size += chunk.len();
        if size > limit {
            return Err(WriteError::TooLarge);
        }
        file.write_all(&chunk).await?;
    }
    file.sync_all().await?;
    Ok(())
}

async fn list_devices(State(state): State<AppState>, request: Request) -> Response {
    let database = match firmware(&state, &request) {
        Ok(value) => value.database,
        Err(response) => return response,
    };
    match database.list_device_firmware().await {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(cause) => database_error(&request, &cause),
    }
}

async fn get_device(
    State(state): State<AppState>,
    Path(device_id): Path<String>,
    request: Request,
) -> Response {
    let database = match firmware(&state, &request) {
        Ok(value) => value.database,
        Err(response) => return response,
    };
    device_response(database, &device_id, request).await
}

async fn device_response(database: &Database, device_id: &str, request: Request) -> Response {
    match database.device_firmware(device_id).await {
        Ok(Some(device)) => Json(device).into_response(),
        Ok(None) => error(&request, StatusCode::NOT_FOUND, "not_found"),
        Err(cause) => database_error(&request, &cause),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChooseRelease {
    release_id: String,
}

async fn choose_release(
    State(state): State<AppState>,
    Path(device_id): Path<String>,
    request: Request,
) -> Response {
    let (request, body): (_, ChooseRelease) = match json(request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let Firmware { store, database } = match firmware(&state, &request) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let device = match database.device_firmware(&device_id).await {
        Ok(Some(device)) => device,
        Ok(None) => return error(&request, StatusCode::NOT_FOUND, "not_found"),
        Err(cause) => return database_error(&request, &cause),
    };
    let Some(release) = store.get(&body.release_id) else {
        return error(
            &request,
            StatusCode::NOT_FOUND,
            "firmware_release_not_found",
        );
    };
    if let Some(reason) = unsuitable(&device, &release) {
        let code = match reason {
            "board_mismatch" => "firmware_board_mismatch",
            "not_updatable" => "firmware_not_updatable",
            _ => "firmware_image_too_large",
        };
        return error(&request, StatusCode::CONFLICT, code);
    }
    if device.build_id.as_deref() == Some(&release.build_id) {
        return error(&request, StatusCode::CONFLICT, "firmware_already_running");
    }
    let ticket = Uuid::new_v4().simple().to_string();
    match database
        .choose_device_firmware(&device_id, &release.id, &ticket, now(), super::id(&request))
        .await
    {
        Ok(()) => device_response(database, &device_id, request).await,
        Err(cause) => database_error(&request, &cause),
    }
}

async fn cancel_update(
    State(state): State<AppState>,
    Path(device_id): Path<String>,
    request: Request,
) -> Response {
    let database = match firmware(&state, &request) {
        Ok(value) => value.database,
        Err(response) => return response,
    };
    match database.device_firmware(&device_id).await {
        Ok(Some(_)) => {}
        Ok(None) => return error(&request, StatusCode::NOT_FOUND, "not_found"),
        Err(cause) => return database_error(&request, &cause),
    }
    match database
        .clear_device_firmware(&device_id, now(), super::id(&request))
        .await
    {
        Ok(()) => device_response(database, &device_id, request).await,
        Err(cause) => database_error(&request, &cause),
    }
}
