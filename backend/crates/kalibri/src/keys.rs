//! The data key at run time (`concept/security-and-privacy.md` 3).
//!
//! The server opens the data key from the `file` slot with the key file
//! (`DATA_KEY` or `secrets/data_key`). An instance without any slot makes a
//! new data key at the first start. When the key file does not open the slot
//! (a restore without `secrets/data_key`, a new key file), the server runs on:
//! everything but the class A fields works, and those show as unreadable until
//! `kalibri admin recover-data-key` opens the data key with the recovery code
//! or `kalibri admin replace-lost-data-key` gives up the old one. The server
//! tries again at the next use, so neither needs a restart.
//!
//! The opened key is kept for the life of the process, in buffers that are
//! wiped when dropped; it is never logged.

use std::sync::Arc;

use kalibri_crypto::{DataKey, FieldKeys, field};
use serde_json::json;
use sqlx::PgPool;
use tokio::sync::OnceCell;

use crate::{
    config::SECRET_KEY_BYTES,
    db::{self, audit::Action, key_slots},
    secret::Secret,
};

/// Why the data key is not open.
#[derive(Debug, thiserror::Error)]
pub enum KeyError {
    /// The key file does not open the `file` slot, or there is none while a
    /// recovery slot exists.
    #[error("the key file does not open the data key")]
    Unavailable,
    #[error("database: {}", db::error_for_log(.0))]
    Database(#[from] sqlx::Error),
}

/// The open data key and its sub-keys.
#[derive(Debug)]
pub struct Unlocked {
    pub data_key: DataKey,
    pub fields: FieldKeys,
}

/// The data key of the server: opened at the first use, then kept.
pub struct Keys {
    key_file: Secret<[u8; SECRET_KEY_BYTES]>,
    unlocked: OnceCell<Arc<Unlocked>>,
}

impl std::fmt::Debug for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Keys([redacted])")
    }
}

impl Keys {
    #[must_use]
    pub fn new(key_file: Secret<[u8; SECRET_KEY_BYTES]>) -> Self {
        Self {
            key_file,
            unlocked: OnceCell::new(),
        }
    }

    /// The open data key. A failure is not kept: the next call tries again.
    pub async fn unlocked(&self, pool: &PgPool) -> Result<Arc<Unlocked>, KeyError> {
        self.unlocked
            .get_or_try_init(|| async {
                let data_key = open_or_create(pool, self.key_file.expose()).await?;
                let fields = data_key.field_keys();
                Ok(Arc::new(Unlocked { data_key, fields }))
            })
            .await
            .cloned()
    }
}

/// Opens the data key with the key file; an instance without any slot gets a
/// new one (audited as `data_key_created`).
pub async fn open_or_create(pool: &PgPool, key_file: &[u8; 32]) -> Result<DataKey, KeyError> {
    if let Some(wrapped) = key_slots::wrapped(pool, key_slots::FILE).await? {
        return field::unwrap_with_key_file(&wrapped, key_file).ok_or(KeyError::Unavailable);
    }
    let data_key = DataKey::generate();
    let mut tx = pool.begin().await?;
    if key_slots::create_first(&mut *tx, &field::wrap_with_key_file(&data_key, key_file)).await? {
        db::audit::record(&mut tx, None, Action::DataKeyCreated, None, None, json!({})).await?;
        tx.commit().await?;
        tracing::info!("made the data key of this instance and wrapped it with the key file");
        return Ok(data_key);
    }
    tx.rollback().await?;
    // Another instance made it at the same moment, or only a recovery slot is left.
    let wrapped = key_slots::wrapped(pool, key_slots::FILE)
        .await?
        .ok_or(KeyError::Unavailable)?;
    field::unwrap_with_key_file(&wrapped, key_file).ok_or(KeyError::Unavailable)
}

/// Logs at the start whether the data key opens (never the key).
pub async fn log_state(keys: &Keys, pool: &PgPool) -> Result<(), sqlx::Error> {
    match keys.unlocked(pool).await {
        Ok(_) => tracing::info!("data key opened with the key file"),
        Err(KeyError::Unavailable) => tracing::warn!(
            "the key file (DATA_KEY or secrets/data_key) does not open the data key: the sensitive \
             fields cannot be read. Put back the key file from the backup, or open the data key \
             with the recovery code of the recovery kit: /app/kalibri admin recover-data-key. \
             Everything else works"
        ),
        Err(KeyError::Database(error)) => return Err(error),
    }
    Ok(())
}
