//! The `calendar-timezone` hint on a calendar collection: a value that names no zone leaves the calendar on the
//! default zone, and a zone database the metadata lookup could not ask is reported, not read as "no zone named".

use calendar_core::failure::Failure;
use calendar_core::time::Zone;
use calendar_ical::{ICalComponent, ICalError};

use super::support::CalDavHarness;
use crate::dav_xml::{Dav, DavResponse, DavXml};
use crate::source::look_up_metadata_zone;

/// A `VTIMEZONE` with daylight rules but no `X-LIC-LOCATION`: placing it needs the zone database, so its lookup is the
/// one that can fail.
const DATABASE_PLACED: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTIMEZONE\r\nTZID:Central European \
                                Time\r\nBEGIN:STANDARD\r\nDTSTART:19701025T030000\r\nTZOFFSETFROM:+0200\r\n\
                                TZOFFSETTO:+0100\r\nRRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU\r\nEND:STANDARD\r\n\
                                BEGIN:DAYLIGHT\r\nDTSTART:19700329T020000\r\nTZOFFSETFROM:+0100\r\n\
                                TZOFFSETTO:+0200\r\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU\r\nEND:DAYLIGHT\r\n\
                                END:VTIMEZONE\r\nEND:VCALENDAR\r\n";

/// One calendar collection response, with `calendar-timezone` holding `text` (or no such property).
fn response_with_zone(text: Option<&str>) -> DavResponse {
    let time_zone = text.map_or_else(String::new, |text| {
        format!(
            "<c:calendar-timezone>{}</c:calendar-timezone>",
            DavXml::escape(text)
        )
    });
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <d:multistatus xmlns:d=\"{}\" xmlns:c=\"{}\" xmlns:cs=\"{}\" xmlns:a=\"{}\">\
         <d:response><d:href>/123/calendars/home/</d:href><d:propstat><d:prop>\
         <d:resourcetype><c:calendar/></d:resourcetype>{time_zone}\
         </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>",
        Dav::DAV,
        Dav::CALDAV,
        Dav::CALENDAR_SERVER,
        Dav::APPLE
    );
    let mut multistatus =
        DavXml::multistatus(body.as_bytes()).expect("the test body is well-formed");
    assert_eq!(multistatus.responses.len(), 1);
    multistatus.responses.remove(0)
}

/// A metadata zone lookup that fails the way the zone database can. The real lookup cannot fail today (both instant
/// ranges are one), so this is the only way to prove the failure is not read as "no zone named".
fn failing_lookup(_calendar: &ICalComponent, _tzid: &str) -> Result<Option<Zone>, ICalError> {
    Err(ICalError::ZoneDatabase(
        "injected: the conversion failed".to_string(),
    ))
}

/// A lookup that answers "no zone named", so the test can tell a fallback from a failure.
fn unmatched_lookup(_calendar: &ICalComponent, _tzid: &str) -> Result<Option<Zone>, ICalError> {
    Ok(None)
}

/// The positive control: a `TZID` the zone database knows by name is used, so the fallbacks below are not simply
/// "always the default zone".
#[tokio::test]
async fn a_metadata_zone_the_database_knows_is_used() {
    let h = CalDavHarness::new();
    let source = h.source().await;
    let response = response_with_zone(Some(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTIMEZONE\r\nTZID:America/New_York\r\nEND:VTIMEZONE\r\n\
         END:VCALENDAR\r\n",
    ));
    let info = source
        .calendar_from_with(&response, "home", &None, look_up_metadata_zone)
        .expect("a readable response is not a failure")
        .expect("the response is a calendar");
    assert_eq!(info.zone, Zone::named("America/New_York").unwrap());
}

/// A response that does not say the zone leaves the calendar on the default zone, as before.
#[tokio::test]
async fn a_calendar_without_a_metadata_zone_uses_the_default_zone() {
    let h = CalDavHarness::new();
    let source = h.source().await;
    let info = source
        .calendar_from_with(
            &response_with_zone(None),
            "home",
            &None,
            look_up_metadata_zone,
        )
        .expect("a readable response is not a failure")
        .expect("the response is a calendar");
    assert_eq!(info.zone, super::support::harness_default_zone());
}

/// Metadata that is not iCalendar at all leaves the calendar on the default zone: the server's hint is not event data,
/// so a value the parser rejects does not fail the calendar list.
#[tokio::test]
async fn malformed_metadata_zone_falls_back_to_the_default_zone() {
    let h = CalDavHarness::new();
    let source = h.source().await;
    for text in [
        "BEGIN:VCALENDAR\r\nthis is not a content line\r\nEND:VCALENDAR\r\n",
        "not a calendar at all",
    ] {
        let info = source
            .calendar_from_with(
                &response_with_zone(Some(text)),
                "home",
                &None,
                look_up_metadata_zone,
            )
            .expect("a value the parser rejects is not a failure")
            .expect("the response is a calendar");
        assert_eq!(
            info.zone,
            super::support::harness_default_zone(),
            "{text:?}"
        );
    }
}

/// A `TZID` that no zone and no definition fits leaves the calendar on the default zone.
#[tokio::test]
async fn an_unmatched_metadata_zone_falls_back_to_the_default_zone() {
    let h = CalDavHarness::new();
    let source = h.source().await;
    let info = source
        .calendar_from_with(
            &response_with_zone(Some(
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTIMEZONE\r\nTZID:Nowhere/Special\r\nEND:VTIMEZONE\r\n\
                 END:VCALENDAR\r\n",
            )),
            "home",
            &None,
            unmatched_lookup,
        )
        .expect("an unmatched zone is not a failure")
        .expect("the response is a calendar");
    assert_eq!(info.zone, super::support::harness_default_zone());
}

/// The zone database failing is reported through the caller's existing error, not read as "no zone named": a calendar
/// whose zone could not be read must not be quietly placed on the default zone.
#[tokio::test]
async fn a_zone_database_failure_is_reported_rather_than_read_as_no_zone() {
    let h = CalDavHarness::new();
    let source = h.source().await;
    let failed = source.calendar_from_with(
        &response_with_zone(Some(DATABASE_PLACED)),
        "home",
        &None,
        failing_lookup,
    );
    match failed {
        Err(Failure::Host(message)) => assert!(
            message.contains("zone database"),
            "the zone-database failure must keep its own text, got {message:?}"
        ),
        other => panic!("a failed zone lookup must be reported, got {other:?}"),
    }
}

/// The same failure ends the calendar list rather than dropping the affected calendar from it: a list that quietly
/// omitted a calendar is a list the caller would take as complete.
#[tokio::test]
async fn a_zone_database_failure_stops_the_calendar_list() {
    let h = CalDavHarness::new();
    h.server.configure(|state| {
        state.collections.get_mut("home").unwrap().time_zone_id =
            Some("Central European Time".to_string());
    });
    let source = h.source().await;

    match source.load_calendars_with(failing_lookup).await {
        Err(Failure::Host(message)) => assert!(
            message.contains("zone database"),
            "the zone-database failure must keep its own text, got {message:?}"
        ),
        other => panic!("a failed zone lookup must stop the list, got {other:?}"),
    }
}
