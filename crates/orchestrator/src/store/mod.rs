//! Single-owner SQLite storage for orchestration state.
mod admission;
mod artifact;
mod codec;
pub(crate) use codec::{new_id, saturating_i64};

mod delete;
mod invocation;
mod observe;
mod owner_lock;
mod query;
mod recovery;
mod run;
mod schedule;
mod session;
mod task;
mod tool_operation;
mod transcript;
mod types;
pub(crate) use admission::StagedInputs;
pub(crate) use artifact::{PublishError, PublishScope, StoredArtifact};
pub(crate) use observe::EventInfo;
pub(crate) use recovery::{
    CODE_EXHAUSTED, CODE_NO_EFFECT, CODE_STORE_UNAVAILABLE, RecoveryPolicy, RecoveryReport,
    Resolution,
};
pub(crate) use schedule::ScheduleFire;
pub(crate) use task::{NewTask, ProgressUpdate, TaskInsertError, TerminalUpdate};
pub(crate) use types::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Settled {
    pub failed: bool,
    pub model_text: String,
    pub result_json: String,
    pub error_code: Option<String>,
}

use crate::error::OrchestratorError;
use owner_lock::OwnerLock;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions};
use std::path::Path;

#[derive(Clone)]
pub(crate) struct SessionStore {
    pub(crate) pool: SqlitePool,
    _owner: std::sync::Arc<OwnerLock>,
    sys_base_secs: i64,
    tok_base: tokio::time::Instant,
    #[cfg(feature = "test-support")]
    pub(crate) fail_admission: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// File name of the SQLite database inside the store directory.
pub(crate) const DB_FILE: &str = "orchestrator.db";

impl SessionStore {
    pub(crate) async fn open(dir: &Path) -> Result<Self, OrchestratorError> {
        std::fs::create_dir_all(dir)
            .map_err(|e| OrchestratorError::storage("create store directory", &e))?;
        let owner = OwnerLock::acquire(&dir.join("owner.lock"))?;
        let options = SqliteConnectOptions::new()
            .filename(dir.join(DB_FILE))
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal);
        let pool_options = SqlitePoolOptions::new();
        // A paused test clock jumps whenever the runtime idles, including while the database
        // thread is still answering; the default 30s would then expire an `acquire` that is about
        // to succeed.
        #[cfg(feature = "test-support")]
        let pool_options = pool_options.acquire_timeout(std::time::Duration::from_secs(24 * 3600));
        let pool = pool_options
            .connect_with(options)
            .await
            .map_err(|e| OrchestratorError::storage("open database", &e))?;
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .map_err(|e| OrchestratorError::storage("migrate database", &e))?;
        Ok(Self {
            pool,
            _owner: std::sync::Arc::new(owner),
            sys_base_secs: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64),
            tok_base: tokio::time::Instant::now(),
            #[cfg(feature = "test-support")]
            fail_admission: std::sync::Arc::default(),
        })
    }
}

/// Awaits database work. Only a paused test clock needs more than that.
#[cfg(not(any(test, feature = "test-support")))]
pub(crate) async fn settle_sql<F: std::future::Future>(fut: F) -> F::Output {
    fut.await
}

/// A paused test clock jumps while the database thread is still answering, so this gives that
/// thread real time between two steps of the clock.
#[cfg(any(test, feature = "test-support"))]
pub(crate) async fn settle_sql<F: std::future::Future>(fut: F) -> F::Output {
    use std::future::Future as _;
    let mut fut = std::pin::pin!(fut);
    let mut tick = std::pin::pin!(tokio::time::sleep(std::time::Duration::from_millis(1)));
    let mut tick_armed = false;
    std::future::poll_fn(|cx| {
        if tick_armed && tick.as_mut().poll(cx).is_ready() {
            std::thread::sleep(std::time::Duration::from_micros(200));
            tick_armed = false;
        }
        if let std::task::Poll::Ready(out) = fut.as_mut().poll(cx) {
            return std::task::Poll::Ready(out);
        }
        if !tick_armed {
            tick.as_mut()
                .reset(tokio::time::Instant::now() + std::time::Duration::from_millis(1));
            let _ = tick.as_mut().poll(cx);
            tick_armed = true;
        }
        std::task::Poll::Pending
    })
    .await
}

mod tool_checkpoint;
