//! Daily copies of the server's SQLite databases, and the offline restore that puts one back.

use std::{
    path::{Path, PathBuf},
    str::FromStr,
    time::Duration,
};

use anyhow::{Context, bail};
use sqlx::{
    ConnectOptions, Connection, SqliteConnection,
    sqlite::{SqliteConnectOptions, SqliteJournalMode},
};
use tokio_util::sync::CancellationToken;

use crate::{config::AppConfig, database::backup::codec::SQLITE_SNAPSHOT_CONFIG_ONLY_USER_VERSION};

const KEEP: usize = 7;
/// Startup has its own work to do first.
const FIRST_CHECK: Duration = Duration::from_secs(60);
const CHECK_EVERY: Duration = Duration::from_secs(60 * 60);
const SERVER_FILE: &str = "vela.db";
const SQLITE_BUSY: i32 = 5;
const SQLITE_LOCKED: i32 = 6;
const SQLITE_CORRUPT: i32 = 11;
const SQLITE_NOTADB: i32 = 26;

/// The primary database file and the data directory around it; `None` for an in-memory database.
pub(crate) fn data_layout(database_url: &str) -> Option<(PathBuf, PathBuf)> {
    let sqlite_url = database_url
        .trim_start_matches("sqlite://")
        .trim_start_matches("sqlite:");
    let (filename, query) = sqlite_url.split_once('?').unwrap_or((sqlite_url, ""));
    // SQLx replaces the filename of an anonymous in-memory database with a generated name.
    if filename == ":memory:"
        || url::form_urlencoded::parse(query.as_bytes())
            .any(|(key, value)| key == "mode" && value == "memory")
    {
        return None;
    }
    let options = SqliteConnectOptions::from_str(database_url).ok()?;
    let file = options.get_filename();
    if file.as_os_str().is_empty() || file == Path::new(":memory:") {
        return None;
    }
    let parent = file
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let data_dir = if parent.ends_with("server") {
        parent.parent().unwrap_or_else(|| Path::new("."))
    } else {
        parent
    };
    Some((file.to_path_buf(), data_dir.to_path_buf()))
}

pub(crate) struct Backups {
    dir: PathBuf,
    /// Name inside a backup, and the live database it copies.
    databases: [(&'static str, PathBuf); 3],
    /// Settings kept in files beside the orchestrator database.
    settings: [(&'static str, PathBuf); 2],
}

#[derive(Debug)]
pub struct Restored {
    pub files: Vec<PathBuf>,
    /// What the backup does not hold; the live file is left as it is.
    pub missing: Vec<&'static str>,
}

impl Backups {
    pub(crate) fn new(config: &AppConfig) -> Option<Self> {
        let (server, data_dir) = data_layout(&config.database.url)?;
        Some(Self {
            dir: data_dir.join("backups"),
            databases: [
                (SERVER_FILE, server),
                (
                    "orchestrator.db",
                    config.orchestrator.store_dir.join("orchestrator.db"),
                ),
                ("news.sqlite", data_dir.join("news").join("news.sqlite")),
            ],
            settings: ["agent_settings.json", "knowledge_mcp_settings.json"]
                .map(|name| (name, config.orchestrator.store_dir.join(name))),
        })
    }

    pub(crate) async fn run_daily(self, stopping: CancellationToken) {
        let mut wait = FIRST_CHECK;
        loop {
            tokio::select! {
                () = stopping.cancelled() => return,
                () = tokio::time::sleep(wait) => {}
            }
            wait = CHECK_EVERY;
            let day = jiff::ZonedDateTime::now().strftime("%Y-%m-%d").to_string();
            if self.dir.join(&day).exists() {
                continue;
            }
            match self.create(&day).await {
                Ok(()) => tracing::info!(event = "daily_backup_created", day),
                Err(error) => {
                    tracing::error!(event = "daily_backup_failed", day, error = %format!("{error:#}"));
                }
            }
        }
    }

    /// Copies every database into `<dir>/<day>`, then drops the oldest days past [`KEEP`]. The day
    /// appears only once it is complete, so a half-written copy is never taken for a backup.
    async fn create(&self, day: &str) -> anyhow::Result<()> {
        let partial = self.dir.join(".partial");
        if partial.exists() {
            tokio::fs::remove_dir_all(&partial).await?;
        }
        create_private_dir(&partial)?;
        if let Err(error) = self.copy_into(&partial).await {
            // On a full disk the half-made copy would keep the live databases from writing.
            let _ = tokio::fs::remove_dir_all(&partial).await;
            return Err(error);
        }
        tokio::fs::rename(&partial, self.dir.join(day)).await?;
        let days = self.days()?;
        for old in &days[..days.len().saturating_sub(KEEP)] {
            tokio::fs::remove_dir_all(old).await?;
        }
        Ok(())
    }

    async fn copy_into(&self, dir: &Path) -> anyhow::Result<()> {
        for (name, live) in &self.databases {
            if live.exists() {
                copy_database(live, &dir.join(name))
                    .await
                    .with_context(|| format!("copy {name}"))?;
            }
        }
        for (name, live) in &self.settings {
            if live.exists() {
                std::fs::copy(live, dir.join(name)).with_context(|| format!("copy {name}"))?;
            }
        }
        Ok(())
    }

    /// Dated backup directories, oldest first. Anything else in the directory is left alone.
    fn days(&self) -> anyhow::Result<Vec<PathBuf>> {
        let mut days = std::fs::read_dir(&self.dir)?
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| jiff::civil::Date::strptime("%Y-%m-%d", name).is_ok())
            })
            .collect::<Vec<_>>();
        days.sort();
        Ok(days)
    }

    /// Puts `source` in place of the live files: a dated backup directory, or one server database
    /// file such as a snapshot exported from the Admin web. Every replaced file is kept beside the
    /// restored one.
    async fn restore(&self, source: &Path) -> anyhow::Result<Restored> {
        let mut missing = Vec::new();
        let mut databases = Vec::new();
        let mut settings = Vec::new();
        if source.is_dir() {
            for (name, live) in &self.databases {
                match source.join(name) {
                    copy if copy.exists() => databases.push((copy, live)),
                    _ => missing.push(*name),
                }
            }
            for (name, live) in &self.settings {
                match source.join(name) {
                    copy if copy.exists() => settings.push((copy, live)),
                    _ => missing.push(*name),
                }
            }
        } else {
            check_server_database(source).await?;
            databases.push((source.to_path_buf(), &self.databases[0].1));
        }
        if databases.is_empty() {
            bail!("{} holds no database backup", source.display());
        }
        // Everything is checked and copied before the first live file moves, so a bad backup, a
        // running server or a full disk leaves the current data alone.
        for (copy, live) in &databases {
            check_integrity(copy).await?;
            if live.exists() {
                release(live).await?;
            }
        }
        let mut staged = Vec::new();
        let result = stage(&databases, &settings, &mut staged).await;
        if let Err(error) = result {
            for (incoming, _) in staged {
                let _ = std::fs::remove_file(incoming);
            }
            return Err(error);
        }
        let stamp = jiff::ZonedDateTime::now()
            .strftime("%Y%m%d-%H%M%S")
            .to_string();
        let mut files: Vec<PathBuf> = Vec::new();
        for (incoming, live) in staged {
            swap(&incoming, live, &stamp).with_context(|| {
                format!("replace {}; already replaced: {files:?}", live.display())
            })?;
            files.push(live.clone());
        }
        Ok(Restored { files, missing })
    }
}

/// `vela-server restore-database <backup>`: runs with the server stopped.
pub async fn restore(config: &AppConfig, source: &Path) -> anyhow::Result<Restored> {
    Backups::new(config)
        .context("the configured database is not a file")?
        .restore(source)
        .await
}

/// Copies every source beside the file it will replace.
async fn stage<'a>(
    databases: &[(PathBuf, &'a PathBuf)],
    settings: &[(PathBuf, &'a PathBuf)],
    staged: &mut Vec<(PathBuf, &'a PathBuf)>,
) -> anyhow::Result<()> {
    let sources = databases
        .iter()
        .map(|source| (source, true))
        .chain(settings.iter().map(|source| (source, false)));
    for ((copy, live), is_database) in sources {
        if let Some(parent) = live.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let incoming = suffixed(live, ".restoring");
        if incoming.exists() {
            std::fs::remove_file(&incoming)?;
        }
        staged.push((incoming.clone(), live));
        // `VACUUM INTO` also reads a write-ahead log lying beside the backup.
        let copied = if is_database {
            copy_database(copy, &incoming).await
        } else {
            std::fs::copy(copy, &incoming).map(drop).map_err(Into::into)
        };
        copied.with_context(|| format!("copy {}", copy.display()))?;
        std::fs::File::open(&incoming)?.sync_all()?;
    }
    Ok(())
}

/// Moves `incoming` over `live`, which never goes missing in between.
fn swap(incoming: &Path, live: &Path, stamp: &str) -> std::io::Result<()> {
    let kept = suffixed(live, &format!(".before-restore-{stamp}"));
    // A log left by a crash belongs to the old file; SQLite would replay it onto the new one.
    for log in ["-wal", "-shm", "-journal"] {
        let path = suffixed(live, log);
        if path.exists() {
            std::fs::rename(path, suffixed(&kept, log))?;
        }
    }
    if live.exists() && std::fs::hard_link(live, &kept).is_err() {
        std::fs::rename(live, &kept)?;
    }
    std::fs::rename(incoming, live)
}

fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// Backups hold transcripts and sealed credentials.
fn create_private_dir(path: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

async fn open(path: &Path) -> Result<SqliteConnection, sqlx::Error> {
    SqliteConnectOptions::new()
        .filename(path)
        .busy_timeout(Duration::from_secs(5))
        .connect()
        .await
}

async fn copy_database(live: &Path, copy: &Path) -> anyhow::Result<()> {
    let mut connection = open(live).await?;
    sqlx::query("VACUUM INTO ?")
        .bind(copy.to_str().context("backup path is not UTF-8")?)
        .execute(&mut connection)
        .await?;
    connection.close().await?;
    Ok(())
}

async fn check_integrity(path: &Path) -> anyhow::Result<()> {
    let mut connection = SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .connect()
        .await
        .with_context(|| format!("open {}", path.display()))?;
    let result: String = sqlx::query_scalar("PRAGMA quick_check(1)")
        .fetch_one(&mut connection)
        .await
        .with_context(|| format!("{} is not a database", path.display()))?;
    connection.close().await?;
    if result != "ok" {
        bail!("{} is damaged: {result}", path.display());
    }
    Ok(())
}

/// Refuses a file that would start as an empty or stripped server: another database of the same
/// backup, an empty download, or a configuration-only export.
async fn check_server_database(path: &Path) -> anyhow::Result<()> {
    let mut connection = SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .connect()
        .await
        .with_context(|| format!("open {}", path.display()))?;
    let is_server: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'providers')",
    )
    .fetch_one(&mut connection)
    .await
    .with_context(|| format!("{} is not a database", path.display()))?;
    let version: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&mut connection)
        .await?;
    connection.close().await?;
    if !is_server {
        bail!(
            "{} is not a server database; to restore Jobs or news, pass the backup directory",
            path.display()
        );
    }
    if version == SQLITE_SNAPSHOT_CONFIG_ONLY_USER_VERSION {
        bail!(
            "{} holds only the configuration; import it from the Admin web instead",
            path.display()
        );
    }
    Ok(())
}

/// Folds the write-ahead log into the file, so the renamed copy is whole. SQLite allows it only
/// while no other process has the database open, which also catches a server still running. A
/// damaged file cannot answer, and is the very thing a restore replaces.
async fn release(path: &Path) -> anyhow::Result<()> {
    let opened = SqliteConnectOptions::new()
        .filename(path)
        .journal_mode(SqliteJournalMode::Delete)
        .busy_timeout(Duration::from_secs(2))
        .connect()
        .await;
    let error = match opened {
        Ok(connection) => return Ok(connection.close().await?),
        Err(error) => error,
    };
    // The low byte is the primary result code.
    let code = error
        .as_database_error()
        .and_then(|error| error.code()?.parse::<i32>().ok())
        .map(|code| code & 0xff);
    match code {
        Some(SQLITE_CORRUPT | SQLITE_NOTADB) => Ok(()),
        Some(SQLITE_BUSY | SQLITE_LOCKED) => Err(error).with_context(|| {
            format!(
                "{} is in use; stop the server before restoring",
                path.display()
            )
        }),
        _ => Err(error).with_context(|| format!("open {}", path.display())),
    }
}

#[cfg(test)]
#[path = "backup_tests.rs"]
mod tests;
