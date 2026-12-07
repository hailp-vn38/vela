use std::io;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};

use orchestrator::ToolError;

use super::super::host_new::host_tool_err;
use super::environment::YoutubeCollectorEnv;
use super::vtt::vtt_to_text;

pub(super) fn valid_video_id(id: &str) -> bool {
    // A video ID is also used as a child directory name for cached subtitles.
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

impl YoutubeCollectorEnv {
    async fn run_ytdlp(&self, args: Vec<std::ffi::OsString>) -> Result<Output, ToolError> {
        let mut command = tokio::process::Command::new(&self.ytdlp_bin);
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        match tokio::time::timeout(self.ytdlp_timeout, command.output()).await {
            Ok(result) => result.map_err(ytdlp_unavailable),
            Err(_) => Err(host_tool_err(
                "YTDLP_TIMEOUT",
                format!(
                    "yt-dlp không trả lời sau {}s; video này có thể thử lại sau",
                    self.ytdlp_timeout.as_secs()
                ),
            )),
        }
    }

    pub(super) async fn fetch_playlist(
        &self,
        url: &str,
    ) -> Result<Vec<(String, String)>, ToolError> {
        http_url(url)?;
        let out = self
            .run_ytdlp(
                ["--flat-playlist", "--print", "%(id)s\t%(title)s", "--", url]
                    .map(Into::into)
                    .to_vec(),
            )
            .await?;
        if !out.status.success() {
            return Err(host_tool_err("YTDLP_FAILED", stderr_tail(&out.stderr)));
        }
        let list: Vec<(String, String)> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| {
                let (id, title) = l.trim().split_once('\t')?;
                valid_video_id(id.trim()).then(|| (id.trim().to_string(), title.trim().to_string()))
            })
            .collect();
        if list.is_empty() {
            return Err(host_tool_err(
                "EMPTY_PLAYLIST",
                "Playlist không có video nào",
            ));
        }
        Ok(list)
    }

    /// Tải phụ đề VTT cho `id` theo thứ tự ngôn ngữ ưu tiên và làm sạch bằng `vtt_to_text`.
    pub(super) async fn fetch_transcript(&self, id: &str) -> Result<String, ToolError> {
        let parsed_langs: Vec<&str> = self
            .langs
            .split(',')
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let orig_langs = parsed_langs
            .iter()
            .map(|l| format!("{l}-orig"))
            .collect::<Vec<_>>()
            .join(",");
        let sub_langs = parsed_langs
            .iter()
            .flat_map(|l| [format!("{l}-orig"), (*l).to_string()])
            .collect::<Vec<_>>()
            .join(",");
        let dir = self.work_dir.join(id);
        std::fs::create_dir_all(&dir).map_err(|e| host_tool_err("IO", e.to_string()))?;

        let mut subs = collect_vtts(&dir)?;
        let mut last_output = None;

        // Ưu tiên tải phụ đề gốc (`*-orig`) trước để tránh bị YouTube trả HTTP 429 khi dịch tự động (`&tlang=`).
        for candidate_langs in [&orig_langs, &sub_langs] {
            if !subs.is_empty() || candidate_langs.is_empty() {
                break;
            }
            let args: Vec<std::ffi::OsString> = vec![
                "--skip-download".into(),
                "--no-playlist".into(),
                "--write-subs".into(),
                "--write-auto-subs".into(),
                "--sub-langs".into(),
                candidate_langs.into(),
                "--sub-format".into(),
                "vtt".into(),
                "-o".into(),
                dir.join("%(id)s.%(ext)s").into(),
                "--".into(),
                format!("https://www.youtube.com/watch?v={id}").into(),
            ];
            last_output = Some(self.run_ytdlp(args).await?);
            subs = collect_vtts(&dir)?;
        }

        if subs.is_empty() {
            return Err(match last_output {
                Some(output) if !output.status.success() => {
                    host_tool_err("YTDLP_FAILED", stderr_tail(&output.stderr))
                }
                _ => host_tool_err(
                    "NO_TRANSCRIPT",
                    format!("Video {id} không có phụ đề cho: {sub_langs}"),
                ),
            });
        }
        let order: Vec<&str> = sub_langs.split(',').collect();
        subs.sort_by_key(|p| {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let rank = order
                .iter()
                .position(|l| name.contains(&format!(".{l}.")))
                .unwrap_or(usize::MAX);
            (rank, name)
        });
        let text = vtt_to_text(
            &std::fs::read_to_string(&subs[0]).map_err(|e| host_tool_err("IO", e.to_string()))?,
        );
        if text.is_empty() {
            return Err(host_tool_err("NO_TRANSCRIPT", "Phụ đề rỗng"));
        }
        Ok(text)
    }
}

fn collect_vtts(dir: &Path) -> Result<Vec<PathBuf>, ToolError> {
    Ok(std::fs::read_dir(dir)
        .map_err(|e| host_tool_err("IO", e.to_string()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "vtt"))
        .collect())
}

fn http_url(url: &str) -> Result<(), ToolError> {
    if url.starts_with("http://") || url.starts_with("https://") {
        Ok(())
    } else {
        Err(host_tool_err("INVALID_URL", "Chỉ hỗ trợ URL http(s)"))
    }
}

fn ytdlp_unavailable(e: io::Error) -> ToolError {
    host_tool_err(
        "YTDLP_UNAVAILABLE",
        format!("Không chạy được yt-dlp (cài bằng `brew install yt-dlp`): {e}"),
    )
}

fn stderr_tail(stderr: &[u8]) -> String {
    let s = String::from_utf8_lossy(stderr);
    let tail: Vec<char> = s.chars().rev().take(600).collect();
    tail.into_iter().rev().collect()
}
