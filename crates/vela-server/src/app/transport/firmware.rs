//! Firmware downloads for Devices.
//!
//! The ticket in the path stands for one Device and one chosen release. ESP32 firmware sends no
//! identity with a download, so the URL has to carry everything.
use crate::{
    app::{AppState, enrollment::ota::unix_seconds},
    services::firmware::{ArtifactKind, download_finished},
};
use axum::{
    body::{Body, Bytes},
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use std::sync::Arc;
use tokio::io::AsyncReadExt;

const CHUNK: usize = 64 * 1024;

pub async fn download(
    State(state): State<AppState>,
    Path((ticket, kind)): Path<(String, String)>,
) -> Response {
    let (Some(store), Some(database)) = (&state.devices.firmware, &state.database) else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let row = match database.device_firmware_by_ticket(&ticket).await {
        Ok(Some(row)) => row,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let release = row.release_id.as_deref().and_then(|id| store.get(id));
    let kind = ArtifactKind::parse(&kind).filter(|kind| kind.over_the_air());
    let Some((release, kind)) = release.zip(kind) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(artifact) = release.artifact(kind) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let last = release.over_the_air().next_back().map(|a| a.kind) == Some(kind);
    let Ok(file) = tokio::fs::File::open(store.artifact_path(&release, kind)).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    if database
        .set_device_firmware_state(&ticket, "downloading", unix_seconds())
        .await
        .is_err()
    {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }

    let size = artifact.size;
    let database = Arc::clone(database);
    let body = futures_util::stream::try_unfold((file, size), move |(mut file, left)| {
        let (database, ticket) = (Arc::clone(&database), ticket.clone());
        async move {
            if left == 0 {
                return Ok::<_, std::io::Error>(None);
            }
            let mut chunk = vec![0; CHUNK.min(left as usize)];
            file.read_exact(&mut chunk).await?;
            let left = left - chunk.len() as u64;
            // With a Content-Length the server stops polling after the last byte, so the end is
            // noticed here and not when the stream runs out.
            if left == 0 && last {
                download_finished(&database, &ticket, unix_seconds()).await;
            }
            Ok(Some((Bytes::from(chunk), (file, left))))
        }
    });
    (
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_owned()),
            (header::CONTENT_LENGTH, size.to_string()),
            (header::CACHE_CONTROL, "no-store".to_owned()),
        ],
        Body::from_stream(body),
    )
        .into_response()
}
