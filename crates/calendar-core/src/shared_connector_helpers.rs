//! Helpers the connectors share. Port of `SharedConnectorHelpers.swift`.

use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Mutex, PoisonError};
use std::task::Poll;

use async_trait::async_trait;
use serde::de::DeserializeOwned;

use crate::connection::SyncStateStore;
use crate::failure::{Failure, Outcome};
use crate::model::{Attendee, Participation, ResponseStatus};
use crate::source_types::{CalendarChange, SourceError};
use crate::write::types::{EventRef, RecurrenceScope};

impl Participation {
    /// A `self` attendee gives their response; an organizer who is you with no attendee entry (an event with no
    /// guests) counts as accepted; anything else is an event you are not on.
    pub fn resolving(attendees: &[Attendee], organizer: Option<&Attendee>) -> Participation {
        if let Some(me) = attendees.iter().find(|a| a.is_self) {
            return Participation::Invited(me.response);
        }
        if organizer.is_some_and(|o| o.is_self) {
            return Participation::Invited(ResponseStatus::Accepted);
        }
        Participation::NotInvited
    }
}

/// The result of [`EventRef::write_target`] (Swift's labelled tuple `(id:, useVersion:)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteTarget {
    /// Id to address the write to.
    pub id: String,
    /// True when the caller's version of the event may be sent as a precondition for this id.
    pub use_version: bool,
}

impl EventRef {
    /// The id a write addresses: the instance, or the series master for `AllInSeries` (whose version differs from the
    /// instance's, so the caller's version cannot lock it; a master ref's own version can).
    pub fn write_target(&self, scope: RecurrenceScope) -> WriteTarget {
        let Some(series) = self.series_id().filter(|s| !s.is_empty()) else {
            return WriteTarget {
                id: self.event_id.clone(),
                use_version: true,
            };
        };
        if scope == RecurrenceScope::AllInSeries {
            WriteTarget {
                id: series.to_string(),
                use_version: series == self.event_id,
            }
        } else {
            WriteTarget {
                id: self.event_id.clone(),
                use_version: true,
            }
        }
    }
}

/// `String(describing: T.self)` for a Swift type: the type's own name without module paths, generics kept.
fn short_type_name<T>() -> String {
    let full = std::any::type_name::<T>();
    let mut out = String::new();
    let mut segment = String::new();
    for ch in full.chars() {
        if ch.is_alphanumeric() || ch == '_' || ch == ':' {
            segment.push(ch);
        } else {
            out.push_str(segment.rsplit("::").next().unwrap_or(""));
            segment.clear();
            out.push(ch);
        }
    }
    out.push_str(segment.rsplit("::").next().unwrap_or(""));
    out
}

/// Decodes a provider response body; any failure becomes `SourceError::InvalidResponse` naming the type (the Rust
/// type name without its module path, so a DTO keeps the name its Swift counterpart had). Every call site in the Swift
/// source decodes a top-level DTO, where the names agree; a generic or nested type would print the Rust spelling
/// (`Vec<Item>`, not Swift's `Array<Item>`).
pub fn decode_response<T: DeserializeOwned>(data: &[u8]) -> Outcome<T> {
    serde_json::from_slice(data).map_err(|_| {
        Failure::Source(SourceError::InvalidResponse(format!(
            "could not decode {}",
            short_type_name::<T>()
        )))
    })
}

/// A per-poll view of a [`SyncStateStore`] that holds writes in memory until [`flush`](PendingSyncState::flush).
///
/// Reads see pending writes and deletions first. Discard the view, or never call `flush`, to leave the underlying
/// store unchanged after a failed poll.
pub struct PendingSyncState<'a> {
    base: &'a dyn SyncStateStore,
    pending: Mutex<Vec<PendingWrite>>,
}

enum PendingWrite {
    RemoveAll(String),
    Set {
        connection_id: String,
        scope: String,
        token: Option<String>,
    },
}

impl<'a> PendingSyncState<'a> {
    /// Creates an empty pending view over `sync_state`.
    pub fn new(sync_state: &'a dyn SyncStateStore) -> PendingSyncState<'a> {
        PendingSyncState {
            base: sync_state,
            pending: Mutex::new(Vec::new()),
        }
    }

    /// Writes every pending operation to the underlying store in the order it was recorded.
    pub async fn flush(&self) {
        let pending = self
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|write| match write {
                PendingWrite::RemoveAll(connection_id) => {
                    PendingWrite::RemoveAll(connection_id.clone())
                }
                PendingWrite::Set {
                    connection_id,
                    scope,
                    token,
                } => PendingWrite::Set {
                    connection_id: connection_id.clone(),
                    scope: scope.clone(),
                    token: token.clone(),
                },
            })
            .collect::<Vec<_>>();
        for write in pending {
            match write {
                PendingWrite::RemoveAll(connection_id) => {
                    self.base.remove_all(&connection_id).await;
                }
                PendingWrite::Set {
                    connection_id,
                    scope,
                    token,
                } => {
                    self.base
                        .set_token(token.as_deref(), &connection_id, &scope)
                        .await;
                }
            }
        }
    }

    /// `Some` when a pending operation determines the answer, `None` when the base store must be read.
    fn pending_token(&self, connection_id: &str, scope: &str) -> Option<Option<String>> {
        let pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        for write in pending.iter().rev() {
            match write {
                PendingWrite::RemoveAll(cleared) if cleared == connection_id => return Some(None),
                PendingWrite::Set {
                    connection_id: written_connection,
                    scope: written_scope,
                    token,
                } if written_connection == connection_id && written_scope == scope => {
                    return Some(token.clone());
                }
                _ => {}
            }
        }
        None
    }
}

#[async_trait]
impl SyncStateStore for PendingSyncState<'_> {
    async fn token(&self, connection_id: &str, scope: &str) -> Option<String> {
        if let Some(pending) = self.pending_token(connection_id, scope) {
            return pending;
        }
        self.base.token(connection_id, scope).await
    }

    async fn set_token(&self, token: Option<&str>, connection_id: &str, scope: &str) {
        self.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(PendingWrite::Set {
                connection_id: connection_id.to_string(),
                scope: scope.to_string(),
                token: token.map(str::to_string),
            });
    }

    async fn remove_all(&self, connection_id: &str) {
        self.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(PendingWrite::RemoveAll(connection_id.to_string()));
    }
}

/// Runs the futures `jobs` yields with at most `limit` in flight, and returns their results in completion order.
/// The first failure ends the run and drops what is still in flight; a job that has not started never starts. This is
/// Swift's task group with a sliding window (`withThrowingTaskGroup` plus `enqueueNext`).
pub async fn run_bounded<T, F>(jobs: impl IntoIterator<Item = F>, limit: usize) -> Outcome<Vec<T>>
where
    F: Future<Output = Outcome<T>>,
{
    let mut jobs = jobs.into_iter();
    let mut active: Vec<Pin<Box<F>>> = Vec::new();
    let mut done: Vec<T> = Vec::new();
    loop {
        while active.len() < limit {
            match jobs.next() {
                Some(job) => active.push(Box::pin(job)),
                None => break,
            }
        }
        if active.is_empty() {
            return Ok(done);
        }
        let (index, result) = std::future::poll_fn(|cx| {
            for (index, job) in active.iter_mut().enumerate() {
                if let Poll::Ready(result) = job.as_mut().poll(cx) {
                    return Poll::Ready((index, result));
                }
            }
            Poll::Pending
        })
        .await;
        drop(active.swap_remove(index));
        done.push(result?);
    }
}

/// One incremental check across a connection's calendars. `check_calendar` returns whether that calendar changed; the
/// first call for a calendar takes its baseline and returns false. A change to the calendar set itself wins over
/// event changes, and calendars that left the set lose their stored tokens.
pub async fn detect_calendar_changes<F, Fut>(
    calendar_ids: &[String],
    set_scope: &str,
    connection_id: &str,
    sync_state: &dyn SyncStateStore,
    mut check_calendar: F,
) -> Outcome<Option<CalendarChange>>
where
    F: FnMut(String) -> Fut,
    Fut: Future<Output = Outcome<bool>>,
{
    let mut ids: Vec<String> = calendar_ids.to_vec();
    ids.sort();
    let set_key = ids.join("\n");

    let previous_key = sync_state.token(connection_id, set_scope).await;
    let set_changed = previous_key
        .as_deref()
        .is_some_and(|previous| previous != set_key);
    if let (Some(previous_key), true) = (&previous_key, set_changed) {
        let current: BTreeSet<&str> = ids.iter().map(String::as_str).collect();
        let before: BTreeSet<&str> = previous_key.split('\n').filter(|s| !s.is_empty()).collect();
        for removed in before.difference(&current) {
            sync_state.set_token(None, connection_id, removed).await;
        }
    }

    let mut changed = BTreeSet::new();
    for id in &ids {
        if check_calendar(id.clone()).await? {
            changed.insert(id.clone());
        }
    }
    sync_state
        .set_token(Some(&set_key), connection_id, set_scope)
        .await;

    if set_changed {
        return Ok(Some(CalendarChange::CalendarsChanged));
    }
    if changed.is_empty() {
        Ok(None)
    } else {
        Ok(Some(CalendarChange::EventsChanged {
            calendar_ids: Some(changed),
        }))
    }
}
