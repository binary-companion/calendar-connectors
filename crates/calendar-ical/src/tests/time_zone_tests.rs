//! Port of `TimeZoneTests.swift`.

use calendar_core::Timestamp;
use calendar_core::all_day::{AllDay, CalendarDate};
use calendar_core::civil;
use calendar_core::time::Zone;

use super::fixtures::at;
use crate::component::{ICalComponent, ICalProperty};
use crate::ical_values::{ICalDateValue, LocalDateTime};
use crate::time_zone_resolver::TimeZoneResolver;
use crate::vtimezone_writer::VTimeZoneWriter;

fn instant(y: i64, m: i64, d: i64) -> Timestamp {
    civil::date_from(y, m, d, 12, 0, 0, &Zone::named("UTC").unwrap()).unwrap()
}

fn same_offsets(a: Option<&Zone>, b: &Zone, year: i64) -> bool {
    let Some(a) = a else {
        return false;
    };
    [
        instant(year, 1, 15),
        instant(year, 3, 20),
        instant(year, 7, 15),
        instant(year, 11, 15),
    ]
    .iter()
    .all(|t| a.offset_seconds(*t) == b.offset_seconds(*t))
}

fn zone(identifier: &str) -> Zone {
    Zone::named(identifier).unwrap()
}

fn calendar_of(definition: ICalComponent) -> ICalComponent {
    ICalComponent::new("VCALENDAR", Vec::new(), vec![definition])
}

/// A zone the resolver chose, or a panic naming the error: these tests assert the zone, and the conversion is total.
fn chosen(result: Result<Option<Zone>, crate::content_line::ICalError>) -> Option<Zone> {
    result.expect("the conversion is total")
}

#[test]
fn resolves_windows_mozilla_and_custom_zones() {
    let resolver = TimeZoneResolver::new();
    let new_york = zone("America/New_York");
    assert!(same_offsets(
        chosen(resolver.zone_for("America/New_York")).as_ref(),
        &new_york,
        2026
    ));
    assert!(same_offsets(
        chosen(resolver.zone_for("Eastern Standard Time")).as_ref(),
        &new_york,
        2026
    ));
    assert!(same_offsets(
        chosen(resolver.zone_for("/mozilla.org/20050126_1/America/New_York")).as_ref(),
        &new_york,
        2026
    ));
    assert_eq!(resolver.zone_for("Nowhere/Special"), Ok(None));

    // A custom TZID defined only by its VTIMEZONE (generated here from Berlin's rules, then renamed).
    let berlin = zone("Europe/Berlin");
    let mut definition =
        VTimeZoneWriter::component(&berlin, instant(2026, 1, 1), instant(2027, 12, 31))
            .unwrap()
            .unwrap();
    definition.set(ICalProperty::with_value("TZID", "My Office Zone"));
    let calendar = calendar_of(definition);
    assert!(same_offsets(
        chosen(TimeZoneResolver::from_calendar(&calendar).zone_for("My Office Zone")).as_ref(),
        &berlin,
        2026
    ));
}

#[test]
fn fixed_offset_fallback_for_a_zone_without_daylight_time() {
    let definition = ICalComponent::new(
        "VTIMEZONE",
        vec![ICalProperty::with_value("TZID", "Custom +0530")],
        vec![ICalComponent::new(
            "STANDARD",
            vec![
                ICalProperty::with_value("DTSTART", "19700101T000000"),
                ICalProperty::with_value("TZOFFSETFROM", "+0530"),
                ICalProperty::with_value("TZOFFSETTO", "+0530"),
            ],
            Vec::new(),
        )],
    );
    let found = TimeZoneResolver::from_calendar(&calendar_of(definition)).zone_for("Custom +0530");
    assert_eq!(
        chosen(found).map(|z| z.offset_seconds(instant(2026, 7, 1))),
        Some(19_800)
    );
}

#[test]
fn x_lic_location_wins() {
    let definition = ICalComponent::new(
        "VTIMEZONE",
        vec![
            ICalProperty::with_value("TZID", "Weird"),
            ICalProperty::with_value("X-LIC-LOCATION", "Asia/Tokyo"),
        ],
        Vec::new(),
    );
    assert_eq!(
        chosen(TimeZoneResolver::from_calendar(&calendar_of(definition)).zone_for("Weird"))
            .map(|z| z.identifier().to_string())
            .as_deref(),
        Some("Asia/Tokyo")
    );
}

#[test]
fn resolves_values_with_the_right_zone() {
    let resolver = TimeZoneResolver::new();
    let floating = zone("America/Los_Angeles");
    let local = LocalDateTime::new(CalendarDate::new(2026, 9, 27), 9, 0, 0);
    let berlin = ICalDateValue::Local {
        local,
        tzid: Some("Europe/Berlin".to_string()),
    };
    let unzoned = ICalDateValue::Local { local, tzid: None };
    assert_eq!(
        resolver.date(&berlin, &floating),
        Ok(Some(at(1_790_492_400)))
    );
    assert_eq!(
        resolver.date(&unzoned, &floating),
        Ok(Some(at(1_790_524_800)))
    );
    let day = CalendarDate::new(2026, 9, 27);
    assert_eq!(
        resolver.date(&ICalDateValue::Date(day), &floating),
        Ok(AllDay::start_of_day(&day, &floating))
    );
    assert_eq!(
        resolver
            .display_zone(&berlin, &floating)
            .unwrap()
            .identifier(),
        "Europe/Berlin"
    );
    let utc_identifier = resolver
        .display_zone(&ICalDateValue::Utc(at(0)), &floating)
        .unwrap()
        .identifier()
        .to_string();
    assert!(utc_identifier == "UTC" || utc_identifier == "GMT");
    assert_eq!(resolver.display_zone(&unzoned, &floating), Ok(floating));
}

#[test]
fn vtimezone_covers_every_transition_in_the_range() {
    let new_york = zone("America/New_York");
    let component = VTimeZoneWriter::component(&new_york, instant(2026, 6, 1), instant(2046, 6, 1))
        .unwrap()
        .unwrap();
    assert_eq!(
        component.property("TZID").map(|p| p.value.as_str()),
        Some("America/New_York")
    );
    let daylight = component.components_named("DAYLIGHT");
    let standard = component.components_named("STANDARD");
    // One DST start and one end per year from a year before the start through the end: 2025 ... 2046.
    assert!(daylight.len() >= 21 && standard.len() >= 21);
    assert!(daylight.iter().all(|d| {
        d.property("TZOFFSETTO").map(|p| p.value.as_str()) == Some("-0400")
            && d.property("TZOFFSETFROM").map(|p| p.value.as_str()) == Some("-0500")
    }));
    assert_eq!(
        daylight[0].property("DTSTART").map(|p| p.value.as_str()),
        Some("20250309T020000")
    );
    assert_eq!(
        VTimeZoneWriter::component(&zone("UTC"), instant(2026, 1, 1), instant(2027, 1, 1)),
        Ok(None)
    );
}

#[test]
fn zone_without_transitions_gets_one_standard_observance() {
    let tokyo = zone("Asia/Tokyo");
    let component = VTimeZoneWriter::component(&tokyo, instant(2026, 1, 1), instant(2027, 1, 1))
        .unwrap()
        .unwrap();
    let standard = component.components_named("STANDARD");
    assert_eq!(standard.len(), 1);
    assert_eq!(
        standard[0].property("TZOFFSETTO").map(|p| p.value.as_str()),
        Some("+0900")
    );
    assert!(component.components_named("DAYLIGHT").is_empty());
}

/// A zone-database lookup answers about the instant it was given, never about a substituted one. `Timestamp::MIN` is
/// far from 1970: Europe/London's first offset change is 1847, and it changes again only after the epoch. If a
/// conversion to the database's own instant fell back to the epoch, a `VTIMEZONE` written from `Timestamp::MIN` would
/// skip the 1847 observance and start at the epoch. Pinned here because that fallback read as plausible, not broken.
#[test]
fn zone_lookups_answer_about_the_instant_given_not_the_epoch() {
    let london = zone("Europe/London");
    let component = VTimeZoneWriter::component(&london, Timestamp::MIN, instant(1860, 1, 1))
        .unwrap()
        .unwrap();
    let transitions: Vec<&str> = component
        .components_named("STANDARD")
        .into_iter()
        .chain(component.components_named("DAYLIGHT"))
        .filter_map(|o| o.property("DTSTART").map(|p| p.value.as_str()))
        .collect();
    // 1847-12-01T00:01:15Z at its pre-change offset.
    assert!(
        transitions
            .iter()
            .any(|dtstart| dtstart.starts_with("18471201")),
        "a range from Timestamp::MIN must see the 1847 change, got {transitions:?}"
    );
}

// Zone queries now consume domain instants directly, so the former conversion-failure injections cannot model a
// real failure here. The successful answers still need to distinguish no transition from a complete transition list.
#[test]
fn writer_includes_the_transition_at_end_but_not_a_later_one() {
    let berlin = zone("Europe/Berlin");
    let end = Timestamp::parse("2027-03-28T01:00:00Z").unwrap();
    let written = VTimeZoneWriter::component(&berlin, instant(2026, 1, 1), end)
        .unwrap()
        .unwrap();
    let starts: Vec<_> = written
        .components
        .iter()
        .map(|component| component.property("DTSTART").unwrap().value.as_str())
        .collect();
    assert_eq!(
        starts,
        [
            "20250330T020000",
            "20251026T030000",
            "20260329T020000",
            "20261025T030000",
            "20270328T020000"
        ]
    );
}

#[test]
fn writer_caps_the_number_of_observances() {
    let berlin = zone("Europe/Berlin");
    let written = VTimeZoneWriter::component(&berlin, instant(2026, 1, 1), instant(2300, 1, 1))
        .unwrap()
        .unwrap();
    assert_eq!(written.components.len(), 400);
}

/// A `VTIMEZONE` with daylight rules but no `X-LIC-LOCATION`, so the resolver must place it by matching offsets and
/// transition months against the zone database: the one path that consults the database while choosing a zone.
fn daylight_definition(tzid: &str) -> ICalComponent {
    let standard = ICalComponent::new(
        "STANDARD",
        vec![
            ICalProperty::with_value("DTSTART", "19701025T030000"),
            ICalProperty::with_value("TZOFFSETFROM", "+0200"),
            ICalProperty::with_value("TZOFFSETTO", "+0100"),
            ICalProperty::with_value("RRULE", "FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU"),
        ],
        Vec::new(),
    );
    let daylight = ICalComponent::new(
        "DAYLIGHT",
        vec![
            ICalProperty::with_value("DTSTART", "19700329T020000"),
            ICalProperty::with_value("TZOFFSETFROM", "+0100"),
            ICalProperty::with_value("TZOFFSETTO", "+0200"),
            ICalProperty::with_value("RRULE", "FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU"),
        ],
        Vec::new(),
    );
    ICalComponent::new(
        "VTIMEZONE",
        vec![ICalProperty::with_value("TZID", tzid)],
        vec![standard, daylight],
    )
}

#[test]
fn resolver_places_custom_daylight_rules() {
    let identifier = "Custom Central European Rules";
    let definition = daylight_definition(identifier);
    let resolver = TimeZoneResolver::from_calendar(&calendar_of(definition));
    assert_eq!(resolver.zone_for("Nowhere/Special"), Ok(None));
    let placed = resolver.zone_for(identifier).unwrap().unwrap();
    assert_eq!(placed.offset_seconds(instant(2000, 1, 15)), 3600);
    assert_eq!(placed.offset_seconds(instant(2000, 7, 15)), 7200);
    let first = placed.next_transition(instant(2000, 1, 1)).unwrap().at;
    let second = placed.next_transition(first).unwrap().at;
    assert_eq!(civil::components(first, &Zone::utc()).month, 3);
    assert_eq!(civil::components(second, &Zone::utc()).month, 10);
}

/// An `EventResource` holding one `VEVENT` and no `VTIMEZONE`.
fn fresh_resource() -> crate::event_resource::EventResource {
    crate::event_resource::EventResource::new(ICalComponent::new(
        "VCALENDAR",
        vec![ICalProperty::with_value("VERSION", "2.0")],
        vec![ICalComponent::new("VEVENT", Vec::new(), Vec::new())],
    ))
    .unwrap()
}

#[test]
fn ensure_time_zones_adds_each_definition_once_and_preserves_existing_bytes_on_retry() {
    let berlin = zone("Europe/Berlin");
    let tokyo = zone("Asia/Tokyo");
    let (start, end) = (instant(2026, 1, 1), instant(2027, 1, 1));
    let mut resource = fresh_resource();
    let event = resource.events()[0].clone();
    let zones = [berlin.clone(), Zone::utc(), tokyo, berlin];
    resource.ensure_time_zones(&zones, start, end).unwrap();
    let identifiers: Vec<_> = resource
        .calendar
        .components_named("VTIMEZONE")
        .iter()
        .map(|component| component.property("TZID").unwrap().value.as_str())
        .collect();
    assert_eq!(identifiers, ["Europe/Berlin", "Asia/Tokyo"]);
    assert_eq!(resource.events(), vec![&event]);

    let before_bytes = resource.serialized();
    resource.ensure_time_zones(&zones, start, end).unwrap();
    assert_eq!(resource.serialized(), before_bytes);
}
