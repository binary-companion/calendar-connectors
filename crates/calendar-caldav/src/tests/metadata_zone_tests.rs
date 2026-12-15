//! The `calendar-timezone` hint on a calendar collection: a value that names no zone leaves the calendar on the
//! default zone. A custom definition can supply a zone even when its TZID is not a recognized name.

use calendar_core::Timestamp;
use calendar_core::time::Zone;

use super::support::CalDavHarness;
use crate::dav_xml::{Dav, DavResponse, DavXml};

/// A `VTIMEZONE` with daylight rules but no `X-LIC-LOCATION`: its offsets and transition months identify a zone.
const DATABASE_PLACED: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTIMEZONE\r\nTZID:Custom Central European Rules\r\nBEGIN:STANDARD\r\nDTSTART:19701025T030000\r\nTZOFFSETFROM:+0200\r\n\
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
        .calendar_from(&response, "home", &None)
        .expect("the response is a calendar");
    assert_eq!(info.zone, Zone::named("America/New_York").unwrap());
}

/// A response that does not say the zone leaves the calendar on the default zone, as before.
#[tokio::test]
async fn a_calendar_without_a_metadata_zone_uses_the_default_zone() {
    let h = CalDavHarness::new();
    let source = h.source().await;
    let info = source
        .calendar_from(&response_with_zone(None), "home", &None)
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
            .calendar_from(&response_with_zone(Some(text)), "home", &None)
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
        .calendar_from(
            &response_with_zone(Some(
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTIMEZONE\r\nTZID:Nowhere/Special\r\nEND:VTIMEZONE\r\n\
                 END:VCALENDAR\r\n",
            )),
            "home",
            &None,
        )
        .expect("the response is a calendar");
    assert_eq!(info.zone, super::support::harness_default_zone());
}

/// A custom TZID is resolved through the collection's own VTIMEZONE, not just by name.
#[tokio::test]
async fn a_custom_metadata_zone_is_resolved_from_its_definition() {
    let h = CalDavHarness::new();
    let source = h.source().await;
    let info = source
        .calendar_from(&response_with_zone(Some(DATABASE_PLACED)), "home", &None)
        .expect("the response is a calendar");
    let january = Timestamp::parse("2000-01-15T12:00:00Z").unwrap();
    let july = Timestamp::parse("2000-07-15T12:00:00Z").unwrap();
    assert_eq!(info.zone.offset_seconds(january), 3600);
    assert_eq!(info.zone.offset_seconds(july), 7200);
}

/// An unrecognized zone hint does not hide the collection from a real calendar list.
#[tokio::test]
async fn an_unrecognized_zone_does_not_drop_the_calendar_from_the_list() {
    let h = CalDavHarness::new();
    h.server.configure(|state| {
        state.collections.get_mut("home").unwrap().time_zone_id =
            Some("Nowhere/Special".to_string());
    });
    let source = h.source().await;
    let calendars = source.load_calendars().await.expect("the list is readable");
    let home = calendars
        .iter()
        .find(|info| info.descriptor.id == "home")
        .expect("home is listed");
    assert_eq!(home.zone, super::support::harness_default_zone());
}
