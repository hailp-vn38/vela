use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revision(pub String);

impl Revision {
    pub(crate) fn of(content: &[u8]) -> Self {
        Self(
            Sha256::digest(content)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Ui,
    Mcp,
    Server,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Page {
    /// Vault-relative path, e.g. `wiki/concepts/a.md`.
    pub path: String,
    pub content: String,
    pub revision: Revision,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Applied {
    /// Vault-relative paths touched by the change.
    pub paths: Vec<String>,
    /// Revision of the written content; `None` for move and delete.
    pub revision: Option<Revision>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TreeNode {
    pub name: String,
    pub path: String,
    pub is_directory: bool,
    pub children: Vec<TreeNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum VaultEvent {
    Changed { paths: Vec<String>, origin: Origin },
    External { paths: Vec<String> },
    Lock { writable: bool },
}
