//! Releases on disk: `<root>/<release id>/release.json` next to one `<kind>.bin` per artifact.
//!
//! The directories are the only record of a release. They are read once at startup and mirrored
//! in memory; an upload collects in `.uploads` and becomes visible by a rename.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Mutex, RwLock},
    time::Duration,
};

const UPLOADS: &str = ".uploads";
const RELEASE_FILE: &str = "release.json";
const MANIFEST_FILE: &str = "manifest.json";
const ABANDONED_AFTER: Duration = Duration::from_secs(3600);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ArtifactKind {
    /// ESP32 application image, installed over the network.
    Ota,
    /// ESP32 whole-flash image, written over USB.
    Full,
    /// Panel application.
    App,
    /// Panel music player.
    Music,
}

impl ArtifactKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Ota => "ota",
            Self::Full => "full",
            Self::App => "app",
            Self::Music => "music",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        [Self::Ota, Self::Full, Self::App, Self::Music]
            .into_iter()
            .find(|kind| kind.as_str() == value)
    }

    /// Whether a Device downloads it by itself.
    pub(crate) fn over_the_air(self) -> bool {
        self != Self::Full
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Artifact {
    pub kind: ArtifactKind,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Release {
    pub id: String,
    pub board_type: String,
    pub board_name: String,
    pub version: String,
    pub build_id: String,
    /// The ESP32 chip in the image header; absent for the panel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chip_id: Option<u16>,
    pub source_revision: Option<String>,
    pub created_at: i64,
    /// In [`ArtifactKind`] order.
    pub artifacts: Vec<Artifact>,
}

impl Release {
    pub(crate) fn artifact(&self, kind: ArtifactKind) -> Option<&Artifact> {
        self.artifacts.iter().find(|a| a.kind == kind)
    }

    /// The files a Device downloads, in the order it should.
    pub(crate) fn over_the_air(&self) -> impl DoubleEndedIterator<Item = &Artifact> {
        self.artifacts.iter().filter(|a| a.kind.over_the_air())
    }
}

/// The `manifest.json` written by the firmware builders, reduced to what a release needs.
#[derive(Deserialize)]
struct Manifest {
    schema_version: u32,
    status: String,
    board_type: String,
    board_name: String,
    firmware_version: String,
    firmware_source_revision: Option<String>,
    artifacts: Vec<ManifestArtifact>,
}

#[derive(Deserialize)]
struct ManifestArtifact {
    kind: ArtifactKind,
    file: String,
    size: u64,
    sha256: String,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum UploadError {
    #[error("firmware_manifest_invalid")]
    Manifest,
    #[error("firmware_file_missing")]
    FileMissing,
    #[error("firmware_checksum_mismatch")]
    Checksum,
    #[error("firmware_image_invalid")]
    Image,
    #[error("firmware storage failed")]
    Io(#[from] io::Error),
}

pub(crate) struct FirmwareStore {
    root: PathBuf,
    releases: RwLock<BTreeMap<String, Release>>,
    /// Publishing and removing move directories; one at a time.
    changing: Mutex<()>,
}

impl FirmwareStore {
    /// Reads the releases under `root` and drops uploads a previous process left unfinished.
    pub(crate) fn open(root: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&root)?;
        let uploads = root.join(UPLOADS);
        if uploads.exists() {
            fs::remove_dir_all(&uploads)?;
        }
        let mut releases = BTreeMap::new();
        for entry in fs::read_dir(&root)? {
            let path = entry?.path();
            let Ok(bytes) = fs::read(path.join(RELEASE_FILE)) else {
                continue;
            };
            match serde_json::from_slice::<Release>(&bytes) {
                Ok(release) if path.ends_with(&release.id) => {
                    releases.insert(release.id.clone(), release);
                }
                _ => tracing::warn!(
                    event = "firmware_release_unreadable",
                    path = %path.display(),
                    "ignoring a firmware release directory"
                ),
            }
        }
        Ok(Self {
            root,
            releases: RwLock::new(releases),
            changing: Mutex::new(()),
        })
    }

    pub(crate) fn list(&self) -> Vec<Release> {
        self.releases.read().unwrap().values().cloned().collect()
    }

    pub(crate) fn get(&self, id: &str) -> Option<Release> {
        self.releases.read().unwrap().get(id).cloned()
    }

    pub(crate) fn artifact_path(&self, release: &Release, kind: ArtifactKind) -> PathBuf {
        artifact_file(&self.root.join(&release.id), kind)
    }

    /// Where one file of an upload goes. Both names must pass [`valid_name`].
    pub(crate) fn upload_path(&self, upload_id: &str, file: &str) -> PathBuf {
        self.root.join(UPLOADS).join(upload_id).join(file)
    }

    /// Turns the files of an upload into a release, once its manifest is there. The upload is gone
    /// afterwards whether or not it was accepted. Uploading the same build again replaces it.
    pub(crate) fn publish(&self, upload_id: &str, now: i64) -> Result<Release, UploadError> {
        let _changing = self.changing.lock().unwrap();
        let upload = self.root.join(UPLOADS).join(upload_id);
        let result = self.publish_from(&upload, now);
        let _ = fs::remove_dir_all(&upload);
        self.drop_abandoned_uploads();
        result
    }

    /// Uploads whose manifest never came. A running upload touches its directory with every file.
    fn drop_abandoned_uploads(&self) {
        let Ok(uploads) = fs::read_dir(self.root.join(UPLOADS)) else {
            return;
        };
        for upload in uploads.flatten() {
            let age = upload
                .metadata()
                .and_then(|metadata| metadata.modified())
                .ok()
                .and_then(|modified| modified.elapsed().ok());
            if age.is_some_and(|age| age > ABANDONED_AFTER) {
                let _ = fs::remove_dir_all(upload.path());
            }
        }
    }

    fn publish_from(&self, upload: &Path, now: i64) -> Result<Release, UploadError> {
        let release = read_upload(upload, now)?;
        let staged = upload.join("release");
        fs::create_dir(&staged)?;
        let manifest: Manifest = read_manifest(upload)?;
        for artifact in &manifest.artifacts {
            fs::rename(
                upload.join(&artifact.file),
                artifact_file(&staged, artifact.kind),
            )?;
        }
        let mut file = fs::File::create(staged.join(RELEASE_FILE))?;
        file.write_all(&serde_json::to_vec_pretty(&release).expect("release serializes"))?;
        file.sync_all()?;
        sync_directory(&staged)?;
        let target = self.root.join(&release.id);
        let replaced = upload.join("replaced");
        let replacing = target.exists();
        if replacing {
            fs::rename(&target, &replaced)?;
        }
        if let Err(error) = fs::rename(&staged, &target) {
            if replacing {
                fs::rename(&replaced, &target)?;
            }
            return Err(error.into());
        }
        sync_directory(&self.root)?;
        self.releases
            .write()
            .unwrap()
            .insert(release.id.clone(), release.clone());
        Ok(release)
    }

    /// `false` when there is no such release.
    pub(crate) fn remove(&self, id: &str) -> io::Result<bool> {
        let _changing = self.changing.lock().unwrap();
        if self.releases.write().unwrap().remove(id).is_none() {
            return Ok(false);
        }
        fs::remove_dir_all(self.root.join(id))?;
        Ok(true)
    }
}

/// A single path component with no way out of its directory.
pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// Makes the renames inside `path` survive a power cut.
fn sync_directory(path: &Path) -> io::Result<()> {
    fs::File::open(path)?.sync_all()
}

fn artifact_file(directory: &Path, kind: ArtifactKind) -> PathBuf {
    directory.join(format!("{}.bin", kind.as_str()))
}

fn read_manifest(upload: &Path) -> Result<Manifest, UploadError> {
    serde_json::from_slice(&fs::read(upload.join(MANIFEST_FILE))?)
        .map_err(|_| UploadError::Manifest)
}

fn read_upload(upload: &Path, now: i64) -> Result<Release, UploadError> {
    let manifest = read_manifest(upload)?;
    if manifest.schema_version != 1
        || manifest.status != "succeeded"
        || !valid_name(&manifest.board_type)
        || !valid_name(&manifest.board_name)
        || manifest.firmware_version.is_empty()
        || manifest.firmware_version.len() > 64
    {
        return Err(UploadError::Manifest);
    }
    let mut artifacts = Vec::new();
    let mut image = None;
    for item in &manifest.artifacts {
        if !valid_name(&item.file)
            || item.file == MANIFEST_FILE
            || artifacts.iter().any(|a: &Artifact| a.kind == item.kind)
        {
            return Err(UploadError::Manifest);
        }
        let bytes = match fs::read(upload.join(&item.file)) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(UploadError::FileMissing);
            }
            Err(error) => return Err(error.into()),
        };
        if bytes.len() as u64 != item.size
            || !hex(&Sha256::digest(&bytes)).eq_ignore_ascii_case(&item.sha256)
        {
            return Err(UploadError::Checksum);
        }
        if item.kind == ArtifactKind::Ota {
            image = Some(Esp32Image::parse(&bytes).ok_or(UploadError::Image)?);
        }
        artifacts.push(Artifact {
            kind: item.kind,
            size: item.size,
            sha256: item.sha256.to_ascii_lowercase(),
        });
    }
    artifacts.sort_by_key(|artifact| artifact.kind);
    let has = |kind| artifacts.iter().any(|a: &Artifact| a.kind == kind);
    let panel = has(ArtifactKind::App) || has(ArtifactKind::Music);
    // One platform per release, and always complete: a panel runs only what its package brings.
    if (image.is_some() || has(ArtifactKind::Full)) == panel
        || (panel && !(has(ArtifactKind::App) && has(ArtifactKind::Music)))
        || (!panel && image.is_none())
    {
        return Err(UploadError::Manifest);
    }
    let (version, build_id, chip_id) = match image {
        Some(image) => (image.version, image.build_id, Some(image.chip_id)),
        None => (manifest.firmware_version, panel_build_id(&artifacts), None),
    };
    Ok(Release {
        id: format!("{}-{}", manifest.board_name, &build_id[..12]),
        board_type: manifest.board_type,
        board_name: manifest.board_name,
        version,
        build_id,
        chip_id,
        source_revision: manifest
            .firmware_source_revision
            .filter(|revision| revision.len() <= 100),
        created_at: now,
        artifacts,
    })
}

/// Covers every file, so a package that only changes the music player is a new build. The panel's
/// `scripts/package.sh` computes the same value for the build it installs over USB.
fn panel_build_id(artifacts: &[Artifact]) -> String {
    let lines: String = artifacts
        .iter()
        .map(|a| format!("{} {}\n", a.kind.as_str(), a.sha256))
        .collect();
    hex(&Sha256::digest(lines.as_bytes()))
}

/// The fields of an ESP32 application image the firmware also reports at runtime.
struct Esp32Image {
    chip_id: u16,
    version: String,
    build_id: String,
}

impl Esp32Image {
    /// Image header (24 bytes), first segment header (8 bytes), then `esp_app_desc_t`.
    fn parse(bytes: &[u8]) -> Option<Self> {
        let description = bytes.get(32..32 + 256)?;
        if bytes[0] != 0xe9 || description[..4] != 0xabcd_5432_u32.to_le_bytes() {
            return None;
        }
        let version = &description[16..48];
        let end = version.iter().position(|b| *b == 0).unwrap_or(32);
        Some(Self {
            chip_id: u16::from_le_bytes([bytes[12], bytes[13]]),
            version: std::str::from_utf8(&version[..end]).ok()?.to_owned(),
            build_id: hex(&description[144..176]),
        })
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
