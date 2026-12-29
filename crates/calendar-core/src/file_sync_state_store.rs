//! A `SyncStateStore` backed by one JSON file. Port of `FileSyncStateStore.swift`.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use async_trait::async_trait;

use crate::connection::{
    ConnectionId, SyncStateStore, SyncStateUpdate, apply_sync_state_updates, lock,
    set_sync_state_token,
};
use crate::failure::{Failure, Outcome};
use crate::files::write_atomic;

type State = BTreeMap<ConnectionId, BTreeMap<String, String>>;

/// A `SyncStateStore` backed by one JSON file. A missing or unreadable file means "no tokens", so a source does
/// a full bootstrap.
///
/// The single-operation methods keep Swift's `try?` behavior: a write failure leaves the in-memory state and is
/// ignored (and the next launch re-bootstraps). [`SyncStateStore::apply_updates`] instead writes the whole batch in
/// one atomic replacement and reports a failure as `Failure::Host` without changing memory or the file.
pub struct FileSyncStateStore {
    path: PathBuf,
    /// `None` until first used (Swift's lazily loaded optional).
    storage: Mutex<Option<State>>,
}

impl FileSyncStateStore {
    /// Creates a store backed by the file at `path`; the file is read when first used.
    pub fn new(path: impl Into<PathBuf>) -> FileSyncStateStore {
        FileSyncStateStore {
            path: path.into(),
            storage: Mutex::new(None),
        }
    }

    /// The loaded state; reads the file on first use and falls back to empty (Swift's `try?` chain).
    fn current<'a>(&self, storage: &'a mut Option<State>) -> &'a mut State {
        storage.get_or_insert_with(|| {
            fs::read(&self.path)
                .ok()
                .and_then(|data| serde_json::from_slice::<State>(&data).ok())
                .unwrap_or_default()
        })
    }

    /// Writes the state and reports any directory, encoding or file failure.
    fn write_state(&self, all: &State) -> Outcome<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(write_failure)?;
        }
        let data = serde_json::to_vec(all).map_err(write_failure)?;
        write_atomic(&self.path, &data).map_err(write_failure)
    }

    /// Writes the state; a failure is ignored, as Swift's `try?` does.
    fn commit(&self, all: &State) {
        let _ = self.write_state(all);
    }
}

#[async_trait]
impl SyncStateStore for FileSyncStateStore {
    async fn token(&self, connection_id: &str, scope: &str) -> Option<String> {
        let mut storage = lock(&self.storage);
        self.current(&mut storage)
            .get(connection_id)
            .and_then(|scopes| scopes.get(scope))
            .cloned()
    }

    async fn set_token(&self, token: Option<&str>, connection_id: &str, scope: &str) {
        let mut storage = lock(&self.storage);
        let all = self.current(&mut storage);
        set_sync_state_token(all, token, connection_id, scope);
        self.commit(all);
    }

    async fn remove_all(&self, connection_id: &str) {
        let mut storage = lock(&self.storage);
        let all = self.current(&mut storage);
        all.remove(connection_id);
        self.commit(all);
    }

    async fn apply_updates(&self, updates: &[SyncStateUpdate]) -> Outcome<()> {
        if updates.is_empty() {
            return Ok(());
        }
        let mut storage = lock(&self.storage);
        let mut next = self.current(&mut storage).clone();
        apply_sync_state_updates(&mut next, updates);
        self.write_state(&next)?;
        *storage = Some(next);
        Ok(())
    }
}

fn write_failure(error: impl std::fmt::Display) -> Failure {
    Failure::Host(format!("could not write sync state: {error}"))
}
