//! Inference API Key secrets and the in-memory key cache checked on every `/v1` request.

use super::InferenceError;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::rand::{SecureRandom, SystemRandom};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use std::{
    collections::HashMap,
    sync::{Mutex, RwLock},
    time::{Duration, Instant},
};

const KEY_PREFIX: &str = "vela-sk-";
/// Characters of the secret kept for display: the fixed prefix plus four random characters.
const DISPLAY_PREFIX_LEN: usize = 12;
const LAST_USED_INTERVAL: Duration = Duration::from_secs(60);

/// A freshly issued secret, shown to the Admin once and never stored.
pub(crate) struct IssuedKey {
    pub(crate) secret: String,
    pub(crate) prefix: String,
    pub(crate) hash: String,
}

pub(crate) fn issue() -> IssuedKey {
    let mut bytes = [0u8; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .expect("system randomness is available");
    let secret = format!("{KEY_PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes));
    IssuedKey {
        prefix: secret[..DISPLAY_PREFIX_LEN].to_owned(),
        hash: hash_secret(&secret),
        secret,
    }
}

pub(crate) fn hash_secret(secret: &str) -> String {
    Sha256::digest(secret.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[derive(Clone, Copy, Debug)]
struct KeyEntry {
    id: i64,
    enabled: bool,
}

/// Hash-to-key map loaded from SQLite. `None` means not loaded yet, or dropped by a failed reload.
#[derive(Default)]
pub(super) struct KeyCache {
    entries: RwLock<Option<HashMap<String, KeyEntry>>>,
    /// Serialises reloads so that a stale read started before a mutation can never overwrite a fresh one.
    reload: tokio::sync::Mutex<()>,
    last_used: Mutex<HashMap<i64, Instant>>,
}

impl KeyCache {
    /// Returns the key id for an enabled key whose secret hashes to `hash`.
    pub(super) async fn lookup(
        &self,
        pool: &SqlitePool,
        secret: &str,
    ) -> Result<i64, InferenceError> {
        self.ensure_loaded(pool).await?;
        let hash = hash_secret(secret);
        let entry = {
            let guard = self.entries.read().unwrap_or_else(|p| p.into_inner());
            guard.as_ref().and_then(|map| map.get(&hash).copied())
        };
        match entry {
            Some(entry) if entry.enabled => {
                self.touch(pool, entry.id);
                Ok(entry.id)
            }
            _ => Err(InferenceError::InvalidApiKey),
        }
    }

    pub(super) async fn invalidate(&self, pool: &SqlitePool) {
        let _reload = self.reload.lock().await;
        let loaded = load(pool).await;
        let mut guard = self.entries.write().unwrap_or_else(|p| p.into_inner());
        *guard = loaded.ok();
    }

    async fn ensure_loaded(&self, pool: &SqlitePool) -> Result<(), InferenceError> {
        if self
            .entries
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .is_some()
        {
            return Ok(());
        }
        let _reload = self.reload.lock().await;
        if self
            .entries
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .is_some()
        {
            return Ok(());
        }
        let loaded = load(pool).await?;
        *self.entries.write().unwrap_or_else(|p| p.into_inner()) = Some(loaded);
        Ok(())
    }

    /// Records `last_used_at` in the background, at most once per key per minute.
    fn touch(&self, pool: &SqlitePool, key_id: i64) {
        let now = Instant::now();
        {
            let mut last = self.last_used.lock().unwrap_or_else(|p| p.into_inner());
            if last
                .get(&key_id)
                .is_some_and(|at| now.duration_since(*at) < LAST_USED_INTERVAL)
            {
                return;
            }
            last.insert(key_id, now);
        }
        let pool = pool.clone();
        tokio::spawn(async move {
            let time = crate::database::unix_seconds().unwrap_or_default();
            let _ = sqlx::query("UPDATE inference_api_keys SET last_used_at = ? WHERE id = ?")
                .bind(time)
                .bind(key_id)
                .execute(&pool)
                .await;
        });
    }
}

async fn load(pool: &SqlitePool) -> Result<HashMap<String, KeyEntry>, InferenceError> {
    let rows: Vec<(String, i64, i64)> =
        sqlx::query_as("SELECT key_hash, id, enabled FROM inference_api_keys")
            .fetch_all(pool)
            .await
            .map_err(|_| InferenceError::Internal)?;
    Ok(rows
        .into_iter()
        .map(|(hash, id, enabled)| {
            (
                hash,
                KeyEntry {
                    id,
                    enabled: enabled != 0,
                },
            )
        })
        .collect())
}
