//! Giải mã ảnh tham chiếu (`data:image/...;base64,...` / `ArtifactStore`) và bộ kết xuất đồ họa
//! SVG / PNG chuẩn không phụ thuộc thư viện ngoài.

use orchestrator_agent_rs::{ToolContext, ToolError};
use serde_json::Value;

use crate::services::task_flow::tools::host_tool_err;
use crate::services::task_flow::tools::media::types::ReferenceImageInput;
use crate::services::task_flow::tools::media::{MAX_IMAGE_REFERENCES, MAX_REFERENCE_IMAGE_BYTES};

pub(crate) async fn resolve_image_references_from_args(
    ctx: Option<&ToolContext>,
    args: &Value,
) -> Result<Vec<ReferenceImageInput>, ToolError> {
    let mut out = Vec::new();

    if let Some(arr) = args.get("reference_artifact_ids").and_then(Value::as_array) {
        if arr.len() > MAX_IMAGE_REFERENCES {
            return Err(host_tool_err(
                "TOO_MANY_REFERENCE_IMAGES",
                format!("At most {MAX_IMAGE_REFERENCES} reference images are allowed"),
            ));
        }
        let tool_ctx = ctx.ok_or_else(|| {
            host_tool_err(
                "ARTIFACT_UNAVAILABLE",
                "ToolContext is required to resolve reference_artifact_ids",
            )
        })?;
        for item in arr {
            let id = item
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    host_tool_err(
                        "INVALID_ARGUMENT",
                        "reference_artifact_ids entries must be non-empty strings",
                    )
                })?;
            out.push(resolve_artifact_image(tool_ctx, id).await?);
        }
    }

    if let Some(arr) = args.get("reference_images").and_then(Value::as_array) {
        for item in arr {
            let raw = item
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    host_tool_err(
                        "INVALID_ARGUMENT",
                        "reference_images entries must be non-empty data URL or base64 strings",
                    )
                })?;
            out.push(decode_data_url_or_base64_image(raw)?);
        }
    }

    if out.len() > MAX_IMAGE_REFERENCES {
        return Err(host_tool_err(
            "TOO_MANY_REFERENCE_IMAGES",
            format!("At most {MAX_IMAGE_REFERENCES} reference images are allowed"),
        ));
    }

    Ok(out)
}

pub(crate) async fn resolve_first_frame_from_args(
    ctx: Option<&ToolContext>,
    args: &Value,
) -> Result<Option<ReferenceImageInput>, ToolError> {
    let artifact_id = args
        .get("first_frame_artifact_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let inline_img = args
        .get("first_frame_image")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if artifact_id.is_some() && inline_img.is_some() {
        return Err(host_tool_err(
            "INVALID_ARGUMENT",
            "Specify at most one of first_frame_artifact_id or first_frame_image",
        ));
    }

    if let Some(id) = artifact_id {
        let tool_ctx = ctx.ok_or_else(|| {
            host_tool_err(
                "ARTIFACT_UNAVAILABLE",
                "ToolContext is required to resolve first_frame_artifact_id",
            )
        })?;
        return Ok(Some(resolve_artifact_image(tool_ctx, id).await?));
    }

    if let Some(raw) = inline_img {
        return Ok(Some(decode_data_url_or_base64_image(raw)?));
    }

    Ok(None)
}

async fn resolve_artifact_image(
    ctx: &ToolContext,
    artifact_id: &str,
) -> Result<ReferenceImageInput, ToolError> {
    let reader = ctx.artifacts().open(artifact_id).await?;
    let meta = reader.metadata();
    if meta.size_bytes > MAX_REFERENCE_IMAGE_BYTES {
        return Err(host_tool_err(
            "REFERENCE_IMAGE_TOO_LARGE",
            format!(
                "Reference artifact '{}' exceeds limit of {} bytes",
                artifact_id, MAX_REFERENCE_IMAGE_BYTES
            ),
        ));
    }
    let declared_mime = meta.mime_type.clone();
    let bytes = reader
        .read_all()
        .await
        .map_err(|e| host_tool_err("ARTIFACT_INTEGRITY", e.to_string()))?;
    let mime_type = sniff_raster_image_mime(&bytes).ok_or_else(|| {
        host_tool_err(
            "UNSUPPORTED_REFERENCE_IMAGE",
            format!(
                "Artifact '{}' (mime={}) is not a supported raster image (png/jpeg/webp/gif)",
                artifact_id, declared_mime
            ),
        )
    })?;
    Ok(ReferenceImageInput {
        bytes,
        mime_type: mime_type.to_string(),
    })
}

fn decode_data_url_or_base64_image(raw: &str) -> Result<ReferenceImageInput, ToolError> {
    let trimmed = raw.trim();
    let (declared_mime, b64_part) = if let Some(rest) = trimmed.strip_prefix("data:") {
        let Some((header, payload)) = rest.split_once(',') else {
            return Err(host_tool_err("INVALID_ARGUMENT", "Malformed data URL"));
        };
        let mime = header
            .split(';')
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        (mime, payload.trim())
    } else {
        (None, trimmed)
    };

    let bytes = decode_base64(b64_part)
        .map_err(|e| host_tool_err("INVALID_ARGUMENT", format!("Invalid base64 image: {e}")))?;
    if bytes.is_empty() {
        return Err(host_tool_err(
            "INVALID_ARGUMENT",
            "Reference image bytes cannot be empty",
        ));
    }
    if (bytes.len() as u64) > MAX_REFERENCE_IMAGE_BYTES {
        return Err(host_tool_err(
            "REFERENCE_IMAGE_TOO_LARGE",
            format!(
                "Reference image exceeds limit of {} bytes",
                MAX_REFERENCE_IMAGE_BYTES
            ),
        ));
    }
    let mime_type = sniff_raster_image_mime(&bytes).ok_or_else(|| {
        host_tool_err(
            "UNSUPPORTED_REFERENCE_IMAGE",
            "Reference image must be a valid raster image (png, jpeg, webp, or gif)",
        )
    })?;
    let _ = declared_mime;
    Ok(ReferenceImageInput {
        bytes,
        mime_type: mime_type.to_string(),
    })
}

fn sniff_raster_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some("image/png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    None
}

pub(crate) fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let mut sextets = Vec::with_capacity(input.len());
    let mut pad = 0usize;
    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            pad += 1;
            continue;
        }
        if pad > 0 {
            return Err("unexpected character after base64 padding".to_string());
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return Err("invalid base64 character".to_string()),
        };
        sextets.push(val);
    }
    let mut out = Vec::with_capacity((sextets.len() * 3) / 4);
    let mut i = 0;
    while i + 4 <= sextets.len() {
        let s0 = sextets[i];
        let s1 = sextets[i + 1];
        let s2 = sextets[i + 2];
        let s3 = sextets[i + 3];
        out.push((s0 << 2) | (s1 >> 4));
        out.push((s1 << 4) | (s2 >> 2));
        out.push((s2 << 6) | s3);
        i += 4;
    }
    let rem = sextets.len() - i;
    if rem == 1 {
        return Err("invalid base64 length".to_string());
    } else if rem == 2 {
        let s0 = sextets[i];
        let s1 = sextets[i + 1];
        out.push((s0 << 2) | (s1 >> 4));
    } else if rem == 3 {
        let s0 = sextets[i];
        let s1 = sextets[i + 1];
        let s2 = sextets[i + 2];
        out.push((s0 << 2) | (s1 >> 4));
        out.push((s1 << 4) | (s2 >> 2));
    }
    Ok(out)
}
