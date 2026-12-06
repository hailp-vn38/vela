//! Exclusive advisory lock on the vault: the holder is the writer.

use crate::WikiError;
use std::path::Path;

pub(super) fn try_lock_vault(root: &Path) -> Result<Option<std::fs::File>, WikiError> {
    let path = root.join(".wiki.lock");
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path).map_err(WikiError::io)?;
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        let result = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if result == 0 {
            Ok(Some(file))
        } else {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::WouldBlock {
                Ok(None)
            } else {
                Err(WikiError::io(error))
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = file;
        Err(WikiError::Io(
            "advisory vault locking requires a Unix platform".into(),
        ))
    }
}
