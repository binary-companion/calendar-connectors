//! Port of `ChangeDetectionTests.swift`.

use std::collections::BTreeSet;
use std::sync::Arc;

use async_trait::async_trait;
use calendar_core::connection::{CredentialStore, SyncStateStore};
use calendar_core::failure::{Failure, Outcome};
use calendar_core::http::{HttpRequest, HttpResponse, HttpTransport};
use calendar_core::source_types::{
    CalendarChange, CalendarSource, PollingCalendarSource, SourceError,
};

use super::support::{
    CalDavHarness, Collection, FailingSyncStateStore, single_ics, single_ics_with,
};

fn events_changed(ids: &[&str]) -> Option<CalendarChange> {
    Some(CalendarChange::EventsChanged {
        calendar_ids: Some(ids.iter().map(|i| i.to_string()).collect::<BTreeSet<_>>()),
    })
}

#[tokio::test]
async fn first_check_is_a_baseline_and_a_quiet_one_is_nil() {
    let h = CalDavHarness::new();
    let source = h.source().await;
    assert_eq!(source.check_for_changes().await.unwrap(), None);
    assert_eq!(source.check_for_changes().await.unwrap(), None);
    // Unchanged tokens need no sync-collection.
    assert!(h.server.requests("REPORT").is_empty());
}

#[tokio::test]
async fn another_clients_edit_and_removal_are_reported() {
    let h = CalDavHarness::new();
    let source = h.source().await;
    source.check_for_changes().await.unwrap();
    h.server.store("home", "single.ics", &single_ics());
    assert_eq!(
        source.check_for_changes().await.unwrap(),
        events_changed(&["home"])
    );
    assert_eq!(source.check_for_changes().await.unwrap(), None);
    h.server.remove("home", "single.ics");
    assert_eq!(
        source.check_for_changes().await.unwrap(),
        events_changed(&["home"])
    );
}

#[tokio::test]
async fn a_new_calendar_is_calendars_changed() {
    let h = CalDavHarness::new();
    let source = h.source().await;
    source.check_for_changes().await.unwrap();
    h.server.configure(|s| {
        s.collections
            .insert("work".to_string(), Collection::new("Work"));
    });
    assert_eq!(
        source.check_for_changes().await.unwrap(),
        Some(CalendarChange::CalendarsChanged)
    );
    assert_eq!(source.check_for_changes().await.unwrap(), None);
    h.server.configure(|s| {
        s.collections.get_mut("work").unwrap().display_name = "Work (renamed)".to_string()
    });
    assert_eq!(
        source.check_for_changes().await.unwrap(),
        Some(CalendarChange::CalendarsChanged)
    );
}

#[tokio::test]
async fn an_expired_token_rebaselines_and_reports_the_calendar() {
    let h = CalDavHarness::new();
    let source = h.source().await;
    source.check_for_changes().await.unwrap();
    h.server.expire_sync_tokens();
    h.server.store("home", "single.ics", &single_ics());
    assert_eq!(
        source.check_for_changes().await.unwrap(),
        events_changed(&["home"])
    );
    assert_eq!(source.check_for_changes().await.unwrap(), None);
}

#[tokio::test]
async fn a_server_without_sync_tokens_falls_back_to_the_ctag() {
    let h = CalDavHarness::new();
    h.server.configure(|s| s.supports_sync = false);
    let source = h.source().await;
    source.check_for_changes().await.unwrap();
    h.server.store("home", "single.ics", &single_ics());
    assert_eq!(
        source.check_for_changes().await.unwrap(),
        events_changed(&["home"])
    );
    assert!(h.server.requests("REPORT").is_empty());
}

#[tokio::test]
async fn auth_expired_ends_the_stream() {
    let h = CalDavHarness::new();
    let source = h.source().await;
    h.credentials
        .set_secrets(
            [("username", "me@icloud.test"), ("password", "revoked")]
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            "c1",
        )
        .await
        .unwrap();
    let mut changes = source.changes();
    let mut received = Vec::new();
    while let Some(change) = changes.recv().await {
        received.push(change);
    }
    assert_eq!(
        received,
        [CalendarChange::SourceFailed(SourceError::AuthExpired)]
    );
}

#[tokio::test]
async fn a_failure_on_one_calendar_does_not_swallow_anothers_change() {
    let h = CalDavHarness::new();
    h.server.configure(|s| {
        s.collections
            .insert("work".to_string(), Collection::new("Work"));
    });
    let source = h.source().await;
    source.check_for_changes().await.unwrap();
    h.server
        .store("home", "a.ics", &single_ics_with("a", "Dentist", &[]));
    h.server
        .store("work", "b.ics", &single_ics_with("b", "Dentist", &[]));
    h.server.fail("REPORT", "/work/", 500);
    assert_eq!(
        source.check_for_changes().await.unwrap_err(),
        Failure::Source(SourceError::Server { status: 500 })
    );
    // `home` was found changed before `work` failed; the retry must still report both.
    assert_eq!(
        source.check_for_changes().await.unwrap(),
        events_changed(&["home", "work"])
    );
    assert_eq!(source.check_for_changes().await.unwrap(), None);
}

#[tokio::test]
async fn switching_the_default_calendar_is_calendars_changed() {
    let h = CalDavHarness::new();
    h.server.configure(|s| {
        s.collections
            .insert("work".to_string(), Collection::new("Work"));
    });
    let source = h.source().await;
    source.check_for_changes().await.unwrap();
    assert_eq!(source.check_for_changes().await.unwrap(), None);
    h.server
        .configure(|s| s.default_calendar = Some("work".to_string()));
    assert_eq!(
        source.check_for_changes().await.unwrap(),
        Some(CalendarChange::CalendarsChanged)
    );
    assert_eq!(source.check_for_changes().await.unwrap(), None);
}

/// Yields before every request, so two checks interleave unless the source keeps them apart.
struct Yielding(Arc<dyn HttpTransport>);

#[async_trait]
impl HttpTransport for Yielding {
    async fn send(&self, request: HttpRequest) -> Outcome<HttpResponse> {
        tokio::task::yield_now().await;
        self.0.send(request).await
    }
}

#[tokio::test]
async fn overlapping_checks_report_a_change_once() {
    let h = CalDavHarness::new();
    let source = h.source_via(Arc::new(Yielding(h.server.clone()))).await;
    source.check_for_changes().await.unwrap();
    h.server.store("home", "single.ics", &single_ics());
    let (first, second) = tokio::join!(source.check_for_changes(), source.check_for_changes());
    assert_eq!(first.unwrap(), events_changed(&["home"]));
    assert_eq!(second.unwrap(), None);
    assert_eq!(h.server.requests("REPORT").len(), 1);
}

/// A harness whose source saves through a store that can be told to fail.
fn failing_harness() -> (CalDavHarness, Arc<FailingSyncStateStore>) {
    let mut h = CalDavHarness::new();
    let failing = Arc::new(FailingSyncStateStore::new(h.sync.clone()));
    h.source_sync = failing.clone();
    (h, failing)
}

async fn stored(h: &CalDavHarness, scope: &str) -> Option<String> {
    h.sync.token("c1", scope).await
}

#[tokio::test]
async fn a_flush_failure_still_delivers_the_change_and_the_next_poll_repeats_it() {
    let (h, failing) = failing_harness();
    let source = h.source().await;
    source.check_for_changes().await.unwrap();
    let marker = stored(&h, "calendar:home").await;
    h.server.store("home", "single.ics", &single_ics());
    failing.set_failing(true);
    assert_eq!(
        source.check_for_changes().await.unwrap(),
        events_changed(&["home"])
    );
    assert_eq!(stored(&h, "calendar:home").await, marker);
    failing.set_failing(false);
    assert_eq!(
        source.check_for_changes().await.unwrap(),
        events_changed(&["home"])
    );
    assert_ne!(stored(&h, "calendar:home").await, marker);
    assert_eq!(source.check_for_changes().await.unwrap(), None);
}

#[tokio::test]
async fn a_flush_failure_with_nothing_to_deliver_is_reported() {
    let (h, failing) = failing_harness();
    let source = h.source().await;
    failing.set_failing(true);
    let result = source.check_for_changes().await;
    assert!(matches!(result, Err(Failure::Host(_))), "{result:?}");
    assert_eq!(stored(&h, "calendars").await, None);
    assert_eq!(stored(&h, "calendar:home").await, None);
}

#[tokio::test]
async fn a_changed_calendar_list_is_saved_all_or_nothing() {
    let (h, failing) = failing_harness();
    let source = h.source().await;
    source.check_for_changes().await.unwrap();
    let signature = stored(&h, "calendars").await;
    h.server.configure(|s| {
        s.collections
            .insert("work".to_string(), Collection::new("Work"));
    });
    failing.set_failing(true);
    assert_eq!(
        source.check_for_changes().await.unwrap(),
        Some(CalendarChange::CalendarsChanged)
    );
    assert_eq!(stored(&h, "calendars").await, signature);
    assert_eq!(stored(&h, "calendar:work").await, None);
    failing.set_failing(false);
    assert_eq!(
        source.check_for_changes().await.unwrap(),
        Some(CalendarChange::CalendarsChanged)
    );
    assert!(stored(&h, "calendar:work").await.is_some());
}
