//! The uploads between the requests of the wizard: in the server's memory only, never on disk
//! or in the database.
//!
//! - An upload belongs to one session and its inventory: any other session, also one of the
//!   same account, gets `404` for its ID, like an unknown one.
//! - One upload per session: a new one replaces it. At most [`MAX_UPLOADS`] on the instance; a
//!   further one is refused (`503 busy`) until one goes.
//! - It goes [`IDLE`] after its last use, at the commit, when it is discarded, when its session
//!   signs out, and when the server stops. Going, it is wiped: the cells are overwritten
//!   (`read::Sheet` zeroizes them), as soon as no request uses it any more.
//! - A sweep every minute removes what is idle ([`Uploads::sweep`]); every use sweeps too.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use uuid::Uuid;

use super::read::Workbook;
use crate::access::InventoryId;

/// How long an upload stays after its last use.
pub const IDLE: Duration = Duration::from_mins(30);
/// Uploads on the instance at once. With [`super::LIMITS`] at most 8 MiB of text each.
pub const MAX_UPLOADS: usize = 4;

/// One upload as read, with its file name.
#[derive(Debug)]
pub struct Upload {
    pub id: Uuid,
    pub file_name: String,
    pub workbook: Workbook,
}

struct Entry {
    inventory: InventoryId,
    session: Uuid,
    last_use: Instant,
    upload: Arc<Upload>,
}

/// The store, part of the app's state.
pub struct Uploads {
    entries: Mutex<HashMap<Uuid, Entry>>,
    /// One file is read at a time: reading takes memory (the container has 256 MiB).
    reading: Arc<Semaphore>,
}

impl Default for Uploads {
    fn default() -> Self {
        Self {
            entries: Mutex::default(),
            reading: Arc::new(Semaphore::new(1)),
        }
    }
}

/// The store is full.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Full;

impl Uploads {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Uuid, Entry>> {
        // A panic while the lock was held leaves nothing half done: entries are whole.
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The turn to read a file, if no other one is being read.
    #[must_use]
    pub fn reading(&self) -> Option<OwnedSemaphorePermit> {
        Arc::clone(&self.reading).try_acquire_owned().ok()
    }

    /// Keeps an upload for this session, replacing the session's earlier one.
    pub fn insert(
        &self,
        inventory: InventoryId,
        session: Uuid,
        file_name: String,
        workbook: Workbook,
        now: Instant,
    ) -> Result<Arc<Upload>, Full> {
        let upload = Arc::new(Upload {
            id: Uuid::now_v7(),
            file_name,
            workbook,
        });
        let mut entries = self.lock();
        sweep_locked(&mut entries, now);
        entries.retain(|_, entry| entry.session != session);
        if entries.len() >= MAX_UPLOADS {
            return Err(Full);
        }
        entries.insert(
            upload.id,
            Entry {
                inventory,
                session,
                last_use: now,
                upload: Arc::clone(&upload),
            },
        );
        Ok(upload)
    }

    /// The upload with this ID, if it is this session's (and inventory's); a use keeps it.
    pub fn get(
        &self,
        id: Uuid,
        inventory: InventoryId,
        session: Uuid,
        now: Instant,
    ) -> Option<Arc<Upload>> {
        let mut entries = self.lock();
        sweep_locked(&mut entries, now);
        let entry = entries.get_mut(&id)?;
        if entry.inventory != inventory || entry.session != session {
            return None;
        }
        entry.last_use = now;
        Some(Arc::clone(&entry.upload))
    }

    /// Removes the upload with this ID, if it is this session's; whether there was one.
    pub fn remove(&self, id: Uuid, inventory: InventoryId, session: Uuid) -> bool {
        let mut entries = self.lock();
        let mine = entries
            .get(&id)
            .is_some_and(|entry| entry.inventory == inventory && entry.session == session);
        if mine {
            entries.remove(&id);
        }
        mine
    }

    /// Removes the upload of a session (sign-out).
    pub fn forget_session(&self, session: Uuid) {
        self.lock().retain(|_, entry| entry.session != session);
    }

    /// Removes what was not used for [`IDLE`].
    pub fn sweep(&self, now: Instant) {
        sweep_locked(&mut self.lock(), now);
    }

    /// Uploads kept now.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

fn sweep_locked(entries: &mut HashMap<Uuid, Entry>, now: Instant) {
    entries.retain(|_, entry| now.saturating_duration_since(entry.last_use) < IDLE);
}

/// Sweeps the store every minute while it exists (started with the server).
pub fn start_sweeper(uploads: &Arc<Uploads>) {
    let uploads = Arc::downgrade(uploads);
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(60));
        loop {
            tick.tick().await;
            let Some(uploads) = uploads.upgrade() else {
                return;
            };
            uploads.sweep(Instant::now());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::{FileType, read::Sheet};

    fn workbook() -> Workbook {
        Workbook {
            file_type: FileType::Csv,
            sheets: vec![Sheet {
                name: "CSV".to_owned(),
                rows: vec![vec!["DEMO-1".to_owned()]],
            }],
        }
    }

    fn ids() -> (InventoryId, InventoryId, Uuid, Uuid) {
        (
            InventoryId::from_session(Uuid::now_v7()),
            InventoryId::from_session(Uuid::now_v7()),
            Uuid::now_v7(),
            Uuid::now_v7(),
        )
    }

    #[test]
    fn an_upload_is_only_for_its_session_and_inventory() {
        let (inventory, other_inventory, session, other_session) = ids();
        let store = Uploads::new();
        let now = Instant::now();
        let upload = store
            .insert(inventory, session, "a.csv".into(), workbook(), now)
            .unwrap();
        assert!(store.get(upload.id, inventory, session, now).is_some());
        assert!(
            store
                .get(upload.id, inventory, other_session, now)
                .is_none()
        );
        assert!(
            store
                .get(upload.id, other_inventory, session, now)
                .is_none()
        );
        assert!(store.get(Uuid::now_v7(), inventory, session, now).is_none());
        assert!(!store.remove(upload.id, inventory, other_session));
        assert!(!store.remove(upload.id, other_inventory, session));
        assert_eq!(store.len(), 1);
        assert!(store.remove(upload.id, inventory, session));
        assert!(store.is_empty());
    }

    #[test]
    fn an_upload_goes_after_it_was_idle() {
        const ALMOST_IDLE: Duration = Duration::from_secs(29 * 60 + 59);
        let (inventory, _, session, _) = ids();
        let store = Uploads::new();
        let start = Instant::now();
        let upload = store
            .insert(inventory, session, "a.csv".into(), workbook(), start)
            .unwrap();
        // A use keeps it another while.
        let later = start + ALMOST_IDLE;
        assert!(store.get(upload.id, inventory, session, later).is_some());
        assert!(
            store
                .get(upload.id, inventory, session, later + ALMOST_IDLE)
                .is_some()
        );
        let idle = later + ALMOST_IDLE + IDLE;
        assert!(store.get(upload.id, inventory, session, idle).is_none());
        assert!(store.is_empty());
        // The sweep removes it without a use.
        let upload = store
            .insert(inventory, session, "a.csv".into(), workbook(), start)
            .unwrap();
        store.sweep(start + IDLE);
        assert!(store.get(upload.id, inventory, session, start).is_none());
    }

    #[test]
    fn one_upload_per_session_and_a_bound_for_the_instance() {
        let (inventory, _, session, _) = ids();
        let store = Uploads::new();
        let now = Instant::now();
        let first = store
            .insert(inventory, session, "a.csv".into(), workbook(), now)
            .unwrap();
        let second = store
            .insert(inventory, session, "b.csv".into(), workbook(), now)
            .unwrap();
        assert!(store.get(first.id, inventory, session, now).is_none());
        assert!(store.get(second.id, inventory, session, now).is_some());
        for _ in 1..MAX_UPLOADS {
            store
                .insert(inventory, Uuid::now_v7(), "c.csv".into(), workbook(), now)
                .unwrap();
        }
        assert_eq!(
            store
                .insert(inventory, Uuid::now_v7(), "d.csv".into(), workbook(), now)
                .unwrap_err(),
            Full
        );
        // An idle one makes room.
        let fresh = now + IDLE;
        assert!(
            store
                .insert(inventory, Uuid::now_v7(), "d.csv".into(), workbook(), fresh)
                .is_ok()
        );
        store.forget_session(session);
        assert_eq!(store.len(), 1);
    }
}
