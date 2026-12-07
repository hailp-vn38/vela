//! Thư mục tạm tự xoá khi drop, dùng cho các lệnh `ffmpeg` của tool media.

use std::path::{Path, PathBuf};

pub(crate) struct TempWorkDir(PathBuf);

impl TempWorkDir {
    /// Tạo `<temp>/<prefix><uuid>`; `purpose` chỉ dùng trong thông báo lỗi.
    pub(crate) fn create(prefix: &str, purpose: &str) -> Result<Self, String> {
        let dir = std::env::temp_dir().join(format!("{prefix}{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("failed to create temp {purpose} dir: {e}"))?;
        Ok(Self(dir))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempWorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
