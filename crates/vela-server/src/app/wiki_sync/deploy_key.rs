//! The SSH deploy key the server generates for sync settings saved from the admin web.

use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use serde::Serialize;
use std::{
    fs,
    path::PathBuf,
    process::{Command, Stdio},
};

/// GitHub's published ed25519 host key; only GitHub remotes are configurable from the web.
const GITHUB_KNOWN_HOSTS: &str =
    "github.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl\n";
const KEY_COMMENT: &str = "vela-wiki-sync";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct PublicKey {
    pub(crate) public_key: String,
    pub(crate) fingerprint: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DeployKeyError {
    Exists,
    KeygenMissing,
    Io(String),
}

pub(crate) struct DeployKey {
    dir: PathBuf,
}

impl DeployKey {
    pub(crate) fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub(crate) fn key_path(&self) -> PathBuf {
        self.dir.join("deploy_key")
    }

    pub(crate) fn known_hosts_path(&self) -> PathBuf {
        self.dir.join("known_hosts")
    }

    fn public_path(&self) -> PathBuf {
        self.dir.join("deploy_key.pub")
    }

    pub(crate) fn exists(&self) -> bool {
        self.key_path().is_file() && self.known_hosts_path().is_file()
    }

    /// The public half, safe to show; the private key never leaves the server.
    pub(crate) fn public(&self) -> Option<PublicKey> {
        let line = fs::read_to_string(self.public_path()).ok()?;
        let line = line.trim();
        Some(PublicKey {
            fingerprint: fingerprint(line)?,
            public_key: line.to_string(),
        })
    }

    /// Creates an ed25519 key with `ssh-keygen`. An existing key is replaced only on `rotate`.
    pub(crate) fn generate(&self, rotate: bool) -> Result<PublicKey, DeployKeyError> {
        let key = self.key_path();
        if key.exists() {
            if !rotate {
                return Err(DeployKeyError::Exists);
            }
            fs::remove_file(&key).map_err(io_at("remove old key", &key))?;
            let _ = fs::remove_file(self.public_path());
        }
        fs::create_dir_all(&self.dir).map_err(io_at("create key folder", &self.dir))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700))
                .map_err(io_at("set key folder permissions", &self.dir))?;
        }
        let output = Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-C", KEY_COMMENT, "-f"])
            .arg(&key)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| match error.kind() {
                std::io::ErrorKind::NotFound => DeployKeyError::KeygenMissing,
                _ => io_at("run ssh-keygen", &key)(error),
            })?;
        if !output.status.success() {
            return Err(DeployKeyError::Io(format!(
                "ssh-keygen {} for {}: {}",
                output.status,
                key.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        let known_hosts = self.known_hosts_path();
        fs::write(&known_hosts, GITHUB_KNOWN_HOSTS)
            .map_err(io_at("write known_hosts", &known_hosts))?;
        self.public().ok_or_else(|| {
            DeployKeyError::Io(format!(
                "read {}: public key is missing or invalid",
                self.public_path().display()
            ))
        })
    }
}

/// Names the step and path, so a failure in prod says what to fix (often folder ownership).
fn io_at<'a>(
    step: &'a str,
    path: &'a std::path::Path,
) -> impl Fn(std::io::Error) -> DeployKeyError + 'a {
    move |error| DeployKeyError::Io(format!("{step} {}: {error}", path.display()))
}

/// `SHA256:<base64>` as `ssh-keygen -l` prints it.
fn fingerprint(line: &str) -> Option<String> {
    let blob = STANDARD.decode(line.split_whitespace().nth(1)?).ok()?;
    let digest = ring::digest::digest(&ring::digest::SHA256, &blob);
    Some(format!(
        "SHA256:{}",
        STANDARD_NO_PAD.encode(digest.as_ref())
    ))
}

#[cfg(test)]
#[path = "deploy_key_tests.rs"]
mod tests;
