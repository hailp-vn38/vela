//! Directory tree of the vault, without following symlinks.

use super::{Scope, TreeNode, Vault};
use crate::WikiError;
use std::path::Path;

impl Vault {
    /// `Scope::All` returns the vault root with `sources` and `wiki` as children.
    pub(super) fn tree(&self, scope: Scope) -> Result<TreeNode, WikiError> {
        match scope.dir() {
            Some(dir) => Ok(self.folder_node(dir, dir)),
            None => Ok(TreeNode {
                name: String::new(),
                path: String::new(),
                is_directory: true,
                children: ["sources", "wiki"]
                    .into_iter()
                    .map(|dir| self.folder_node(dir, dir))
                    .collect(),
            }),
        }
    }

    fn folder_node(&self, name: &str, relative: &str) -> TreeNode {
        let mut children = Vec::new();
        if let Ok(entries) = std::fs::read_dir(self.root.join(relative)) {
            for entry in entries.flatten() {
                let file_name = entry.file_name().to_string_lossy().into_owned();
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if file_name.starts_with('.') || kind.is_symlink() {
                    continue;
                }
                let child = Path::new(relative).join(&file_name).display().to_string();
                if kind.is_dir() {
                    children.push(self.folder_node(&file_name, &child));
                } else {
                    children.push(TreeNode {
                        name: file_name,
                        path: child,
                        is_directory: false,
                        children: Vec::new(),
                    });
                }
            }
        }
        children.sort_by(|a, b| {
            b.is_directory
                .cmp(&a.is_directory)
                .then_with(|| a.name.cmp(&b.name))
        });
        TreeNode {
            name: name.to_string(),
            path: relative.to_string(),
            is_directory: true,
            children,
        }
    }
}
