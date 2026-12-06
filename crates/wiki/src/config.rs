use std::path::{Path, PathBuf};

/// Configuration a server needs to open a wiki vault.
///
/// The index lives at a fixed `<root>/.wiki/wiki.sqlite`.
#[derive(Debug, Clone)]
pub struct WikiConfig {
    pub root: PathBuf,
}

impl WikiConfig {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().to_path_buf(),
        }
    }
}
