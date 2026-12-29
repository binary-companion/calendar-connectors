//! The held iCalendar feed, its reported snapshot and the generation bookkeeping that orders overlapping fetches.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use calendar_core::Timestamp;

use crate::feed_fetcher::FeedValidators;
use crate::feed_parser::{ParsedFeed, UnreadableRule};

/// What `check_for_changes` found out about the fetch it just made, relative to what it had reported before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Report {
    Changed,
    Unchanged,
    Stale,
}

/// What a fetch needs to know about the held feed, read together.
pub(crate) struct Snapshot {
    pub body: Option<Arc<Vec<u8>>>,
    pub fingerprint: Option<Arc<Vec<u8>>>,
    pub validators: Option<FeedValidators>,
}

#[derive(Default)]
struct FeedStateData {
    feed: Option<Arc<ParsedFeed>>,
    body: Option<Arc<Vec<u8>>>,
    /// What the retained part of the feed looks like; this, not the raw body, decides whether anything changed.
    fingerprint: Option<Arc<Vec<u8>>>,
    validators: Option<FeedValidators>,
    fetched_at: Option<Timestamp>,
    issued: i64,
    stored_generation: i64,
    /// Newest fetch that found the feed unchanged. Kept apart from `stored_generation` so that a newer "unchanged"
    /// answer does not stop an older fetch that saw genuinely different content from being stored (see `report`).
    unchanged_generation: i64,
    reported_body: Option<Arc<Vec<u8>>>,
    previous_reported_body: Option<Arc<Vec<u8>>>,
    reported_generation: i64,
    reported_unreadable: BTreeSet<UnreadableRule>,
    unreadable_generation: i64,
}

/// What the source has loaded: the parsed feed, the bytes it came from (to spot a change) and what the server said
/// about that version. Swift's actor; here a `std` mutex that no method holds across an `.await` (none awaits).
pub(crate) struct FeedState {
    data: Mutex<FeedStateData>,
}

impl FeedState {
    pub(crate) fn new() -> FeedState {
        FeedState {
            data: Mutex::new(FeedStateData::default()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, FeedStateData> {
        self.data.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn feed(&self) -> Option<Arc<ParsedFeed>> {
        self.lock().feed.clone()
    }

    pub(crate) fn fingerprint(&self) -> Option<Arc<Vec<u8>>> {
        self.lock().fingerprint.clone()
    }

    pub(crate) fn validators(&self) -> Option<FeedValidators> {
        self.lock().validators.clone()
    }

    pub(crate) fn fetched_at(&self) -> Option<Timestamp> {
        self.lock().fetched_at
    }

    /// The unreadable-rule keys not reported yet; the set then becomes `current`, so a rule that was fixed and breaks
    /// again, or is edited, is new again. A fetch older than one already applied changes nothing, so the set never
    /// moves backwards.
    pub(crate) fn new_unreadable(
        &self,
        current: &[UnreadableRule],
        generation: i64,
    ) -> BTreeSet<UnreadableRule> {
        let mut state = self.lock();
        if generation <= state.unreadable_generation {
            return BTreeSet::new();
        }
        state.unreadable_generation = generation;
        let current: BTreeSet<UnreadableRule> = current.iter().cloned().collect();
        let fresh = current
            .difference(&state.reported_unreadable)
            .cloned()
            .collect();
        state.reported_unreadable = current;
        fresh
    }

    /// Taken when a fetch starts, so a fetch that finishes after a newer one can be told apart.
    pub(crate) fn next_generation(&self) -> i64 {
        let mut state = self.lock();
        state.issued += 1;
        state.issued
    }

    /// Keeps the feed only if no newer fetch has stored one already.
    pub(crate) fn store(
        &self,
        feed: Arc<ParsedFeed>,
        body: Arc<Vec<u8>>,
        fingerprint: Arc<Vec<u8>>,
        validators: FeedValidators,
        generation: i64,
        at: Timestamp,
    ) {
        let mut state = self.lock();
        if generation <= state.stored_generation {
            return;
        }
        state.stored_generation = generation;
        state.feed = Some(feed);
        state.body = Some(body);
        state.fingerprint = Some(fingerprint);
        state.validators = Some(validators);
        state.fetched_at = Some(at);
    }

    /// What `check_for_changes` last saw, independent of what `events_in` loaded. The first report has no earlier one,
    /// so `prior` (the fingerprint held when the check began) stands in for it. A check whose fetch is older than one
    /// already reported says nothing, so overlapping checks report a change once and never report one backwards.
    pub(crate) fn report(
        &self,
        body: &Arc<Vec<u8>>,
        generation: i64,
        prior: Option<&Arc<Vec<u8>>>,
    ) -> Report {
        let mut state = self.lock();
        if generation <= state.reported_generation {
            // An older fetch can still be the first to see a change (the server answered a newer request with the old
            // feed). Report a body that differs from the last two reported ones, once; never move the generation back.
            let Some(reported) = state.reported_body.clone() else {
                return Report::Stale;
            };
            if *body == reported || state.previous_reported_body.as_ref() == Some(body) {
                return Report::Stale;
            }
            state.previous_reported_body = Some(reported);
            state.reported_body = Some(body.clone());
            return Report::Changed;
        }
        state.reported_generation = generation;
        let last = state.reported_body.clone().or_else(|| prior.cloned());
        if let Some(reported) = state.reported_body.clone()
            && reported != *body
        {
            state.previous_reported_body = Some(reported);
        }
        state.reported_body = Some(body.clone());
        match last {
            Some(last) if last != *body => Report::Changed,
            _ => Report::Unchanged,
        }
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        let state = self.lock();
        Snapshot {
            body: state.body.clone(),
            fingerprint: state.fingerprint.clone(),
            validators: state.validators.clone(),
        }
    }

    /// The feed is unchanged: keep what is held and restart its age. A fetch older than the stored feed is ignored:
    /// what it found is no longer news, and its validators would replace newer ones.
    pub(crate) fn unchanged(
        &self,
        validators: Option<FeedValidators>,
        body: Option<Arc<Vec<u8>>>,
        generation: i64,
        at: Timestamp,
    ) {
        let mut state = self.lock();
        if generation <= state.stored_generation.max(state.unchanged_generation) {
            return;
        }
        state.unchanged_generation = generation;
        if let Some(body) = body {
            state.body = Some(body);
        }
        if let Some(validators) = validators
            && validators.has_any()
        {
            state.validators = Some(validators);
        }
        state.fetched_at = Some(at);
    }
}

