//! Video concatenation seam (`VideoConcatBackend`) and its default in-process / `ffmpeg` backend.

use std::path::PathBuf;

use super::mp4::{encode_minimal_mp4, find_iso_bmff_box, inspect_mp4_duration_secs};
use super::{DEFAULT_VIDEO_HEIGHT, DEFAULT_VIDEO_WIDTH, normalize_video_stem};

/// Một clip video đầu vào đã được xác thực toàn vẹn SHA-256 từ `ArtifactStore` để chuyển xuống [`VideoConcatBackend`].
#[derive(Debug, Clone)]
#[allow(dead_code)] // trường là một phần giao diện backend; backend mặc định chưa đọc
pub struct VideoConcatInputClip {
    pub artifact_id: String,
    pub filename: String,
    pub bytes: Vec<u8>,
    pub duration_secs: u32,
}

/// Yêu cầu ghép nối nhiều clip video gửi tới [`VideoConcatBackend`].
#[derive(Debug, Clone)]
#[allow(dead_code)] // trường là một phần giao diện backend; backend mặc định chưa đọc
pub struct VideoConcatRequest {
    pub filename: String,
    pub title: Option<String>,
    pub clips: Vec<VideoConcatInputClip>,
}

/// Kết quả video MP4 sau khi ghép nối từ [`VideoConcatBackend`].
#[derive(Debug, Clone)]
pub struct ConcatenatedVideoPayload {
    pub filename: String,
    pub mime_type: String,
    pub bytes: Vec<u8>,
    pub duration_secs: u32,
}

/// Seam mở rộng cho phép ghép nối nhiều clip video MP4 thành một file MP4 hoàn chỉnh.
#[async_trait::async_trait]
pub trait VideoConcatBackend: Send + Sync {
    async fn concat_videos(
        &self,
        req: &VideoConcatRequest,
    ) -> Result<ConcatenatedVideoPayload, String>;
}

/// Thực thi mặc định cho [`VideoConcatBackend`]:
/// - Hỗ trợ ghép in-process cho container ISO BMFF `MP4_STREAM|` của `DefaultVideoGeneratorBackend`.
/// - Sử dụng `ffmpeg -f concat -safe 0 -c copy -movflags +faststart` (kèm fallback chuẩn hóa codec) cho stream video H.264/AAC thực tế.
#[derive(Debug, Clone, Default)]
pub struct DefaultVideoConcatBackend;

struct TempConcatDir(PathBuf);

impl TempConcatDir {
    fn create() -> Result<Self, String> {
        let dir = std::env::temp_dir().join(format!("orch_video_concat_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("failed to create temp concat dir: {e}"))?;
        Ok(Self(dir))
    }
}

impl Drop for TempConcatDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[async_trait::async_trait]
impl VideoConcatBackend for DefaultVideoConcatBackend {
    async fn concat_videos(
        &self,
        req: &VideoConcatRequest,
    ) -> Result<ConcatenatedVideoPayload, String> {
        if req.clips.len() < 2 {
            return Err("At least 2 video clips are required for concatenation".to_string());
        }
        let safe_name = format!(
            "{}.mp4",
            normalize_video_stem(&req.filename, "video-merged")
        );
        let sum_duration: u32 = req
            .clips
            .iter()
            .map(|c| c.duration_secs.max(1))
            .sum::<u32>()
            .max(1);

        // 1. Nhánh in-process cho container của `DefaultVideoGeneratorBackend` (`mdat` bắt đầu bằng `MP4_STREAM|`)
        let synthetic_payloads: Option<Vec<&str>> = req
            .clips
            .iter()
            .map(|c| {
                find_iso_bmff_box(&c.bytes, b"mdat")
                    .and_then(|mdat| std::str::from_utf8(mdat).ok())
                    .filter(|s| s.starts_with("MP4_STREAM|"))
            })
            .collect();

        if let Some(streams) = synthetic_payloads {
            let mut width = DEFAULT_VIDEO_WIDTH;
            let mut height = DEFAULT_VIDEO_HEIGHT;
            let mut scenes = Vec::with_capacity(streams.len());
            for (idx, stream) in streams.into_iter().enumerate() {
                for part in stream.split('|') {
                    if idx == 0 {
                        if let Some(w) = part.strip_prefix("w=").and_then(|v| v.parse::<u32>().ok())
                        {
                            width = w;
                        } else if let Some(h) =
                            part.strip_prefix("h=").and_then(|v| v.parse::<u32>().ok())
                        {
                            height = h;
                        }
                    }
                    if let Some(p) = part.strip_prefix("prompt=") {
                        scenes.push(p.to_string());
                    }
                }
            }
            let merged_prompt = if scenes.is_empty() {
                format!("concat({} clips)", req.clips.len())
            } else {
                scenes.join(" + ")
            };
            let bytes = encode_minimal_mp4(&merged_prompt, width, height, sum_duration);
            return Ok(ConcatenatedVideoPayload {
                filename: safe_name,
                mime_type: "video/mp4".to_string(),
                bytes,
                duration_secs: sum_duration,
            });
        }

        // 2. Nhánh video MP4 thực tế qua `ffmpeg`
        let temp_dir = TempConcatDir::create()?;
        let mut list_content = String::new();
        let mut clip_paths = Vec::with_capacity(req.clips.len());
        for (idx, clip) in req.clips.iter().enumerate() {
            let file_name = format!("clip_{idx:03}.mp4");
            let clip_path = temp_dir.0.join(&file_name);
            std::fs::write(&clip_path, &clip.bytes)
                .map_err(|e| format!("failed to write temp clip {file_name}: {e}"))?;
            list_content.push_str(&format!("file '{file_name}'\n"));
            clip_paths.push(clip_path);
        }
        let list_path = temp_dir.0.join("concat.txt");
        std::fs::write(&list_path, &list_content)
            .map_err(|e| format!("failed to write concat.txt: {e}"))?;
        let merged_path = temp_dir.0.join("merged.mp4");

        let copy_status = tokio::process::Command::new("ffmpeg")
            .current_dir(&temp_dir.0)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "concat",
                "-safe",
                "0",
                "-i",
                "concat.txt",
                "-c",
                "copy",
                "-movflags",
                "+faststart",
                "merged.mp4",
            ])
            .output()
            .await
            .map_err(|e| format!("failed to invoke ffmpeg for video_concat: {e}"))?;

        if !copy_status.status.success() || !merged_path.exists() {
            // Fallback: re-encode sang chuẩn H.264 + AAC đồng nhất nếu stream copy không tương thích
            let reencode = tokio::process::Command::new("ffmpeg")
                .current_dir(&temp_dir.0)
                .args([
                    "-y",
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-f",
                    "concat",
                    "-safe",
                    "0",
                    "-i",
                    "concat.txt",
                    "-vf",
                    "scale=1280:720:force_original_aspect_ratio=decrease,pad=1280:720:(ow-iw)/2:(oh-ih)/2,setsar=1",
                    "-r",
                    "30",
                    "-c:v",
                    "libx264",
                    "-preset",
                    "veryfast",
                    "-pix_fmt",
                    "yuv420p",
                    "-c:a",
                    "aac",
                    "-movflags",
                    "+faststart",
                    "merged.mp4",
                ])
                .output()
                .await
                .map_err(|e| format!("failed to invoke ffmpeg fallback for video_concat: {e}"))?;

            if !reencode.status.success() || !merged_path.exists() {
                let stderr = String::from_utf8_lossy(&reencode.stderr);
                return Err(format!("ffmpeg video_concat failed: {}", stderr.trim()));
            }
        }

        let merged_bytes = std::fs::read(&merged_path)
            .map_err(|e| format!("failed to read merged MP4 output: {e}"))?;
        let actual_duration = inspect_mp4_duration_secs(&merged_bytes).unwrap_or(sum_duration);

        Ok(ConcatenatedVideoPayload {
            filename: safe_name,
            mime_type: "video/mp4".to_string(),
            bytes: merged_bytes,
            duration_secs: actual_duration,
        })
    }
}
