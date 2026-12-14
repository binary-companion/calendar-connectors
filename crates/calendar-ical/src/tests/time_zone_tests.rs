//! Port of `TimeZoneTests.swift`.

use std::sync::Mutex;
use std::sync::PoisonError;
use std::sync::atomic::{AtomicUsize, Ordering};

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

/// A conversion that always fails, standing in for a range drift that cannot happen today: the only way to reach the
/// writer's error path, so the test can prove it is distinct from the database's normal answers.
fn never_converts(_at: Timestamp) -> Result<jiff::Timestamp, crate::content_line::ICalError> {
    Err(crate::content_line::ICalError::ZoneDatabase(
        "injected: the conversion failed".to_string(),
    ))
}

/// Conversions made by [`counting_conversion`]. A `Convert` is a plain `fn` pointer, so it cannot capture its state;
/// these statics let a test count a call's conversions and fail it at a chosen one. The tests that use them hold
/// [`CONVERSION_LOCK`], so they cannot see each other's counts.
static CONVERSIONS: AtomicUsize = AtomicUsize::new(0);
static FAIL_AFTER: AtomicUsize = AtomicUsize::new(usize::MAX);
static CONVERSION_LOCK: Mutex<()> = Mutex::new(());

/// Counts the conversion and, after `FAIL_AFTER` of them, fails: the same conversion as production, except that a test
/// can put the failure after any number of successful questions. That is what makes a failure late rather than
/// immediate, so the writer is known to have built an observance before it.
fn counting_conversion(at: Timestamp) -> Result<jiff::Timestamp, crate::content_line::ICalError> {
    let count = CONVERSIONS.fetch_add(1, Ordering::SeqCst) + 1;
    if count > FAIL_AFTER.load(Ordering::SeqCst) {
        return Err(crate::content_line::ICalError::ZoneDatabase(
            "injected: the conversion failed".to_string(),
        ));
    }
    crate::zone_support::jiff_instant(at)
}

/// Runs `count` from zero with no injected failure, and fails the call on the conversion after `ok_conversions`.
fn measure_conversions(ok_conversions: Option<usize>) {
    CONVERSIONS.store(0, Ordering::SeqCst);
    FAIL_AFTER.store(ok_conversions.unwrap_or(usize::MAX), Ordering::SeqCst);
}

fn conversions_so_far() -> usize {
    let count = CONVERSIONS.load(Ordering::SeqCst);
    FAIL_AFTER.store(usize::MAX, Ordering::SeqCst);
    count
}

/// The writer separates a failed zone-database question from a zone that genuinely has no transitions:
///
/// * Asia/Tokyo has no total-offset change in the range, so it is written as one `STANDARD` observance.
/// * The same call with a failing conversion is an error, and no definition at all: it must not fall into the
///   transitionless path above, whose `STANDARD` observance would encode a zone whose rules were never read, and must
///   not return a partial series of observances either.
#[test]
fn writer_reports_a_failed_conversion_instead_of_a_synthetic_or_partial_definition() {
    let tokyo = zone("Asia/Tokyo");
    // The normal answer for a transitionless zone: one STANDARD observance, no error.
    let written = VTimeZoneWriter::component_with(
        &tokyo,
        instant(2026, 1, 1),
        instant(2027, 1, 1),
        crate::zone_support::jiff_instant,
    )
    .expect("the conversion is total")
    .expect("Tokyo is not UTC, so it gets a definition");
    assert_eq!(written.components_named("STANDARD").len(), 1);

    // The same question with the conversion failing: an error, and nothing written.
    let failed = VTimeZoneWriter::component_with(
        &tokyo,
        instant(2026, 1, 1),
        instant(2027, 1, 1),
        never_converts,
    );
    assert!(
        matches!(failed, Err(crate::content_line::ICalError::ZoneDatabase(_))),
        "a failed conversion must not read as a transitionless zone, got {failed:?}"
    );
}

/// A zone that does have transitions must not be written partially when the conversion fails partway: the error is
/// returned and no `VTIMEZONE` escapes. Europe/Berlin changes offset twice a year, so 2026-2028 has several
/// transitions. The first run counts the conversions a whole definition takes; the same range is then asked again with
/// the failure on its last conversion, so every observance was built before it and the effect is a partial definition
/// being discarded, not a call that failed on its first question.
#[test]
fn writer_does_not_return_a_partial_definition_when_a_later_question_fails() {
    let _lock = CONVERSION_LOCK
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let berlin = zone("Europe/Berlin");
    let (start, end) = (instant(2026, 1, 1), instant(2028, 1, 1));

    // Positive control: with every conversion succeeding, this range is written in full. The counts below therefore
    // describe a call that would otherwise have produced a definition.
    measure_conversions(None);
    let written = VTimeZoneWriter::component_with(&berlin, start, end, counting_conversion)
        .expect("the conversion is total")
        .expect("Berlin is not UTC, so it gets a definition");
    let total = conversions_so_far();
    let observances =
        written.components_named("STANDARD").len() + written.components_named("DAYLIGHT").len();
    assert!(
        observances >= 2,
        "Berlin changes offset twice a year, so the range must hold observances to discard, got {observances}"
    );
    assert!(
        total > observances,
        "each observance takes more than one conversion, so {observances} observances take more than {observances} \
         conversions, got {total}"
    );

    // The failure on the last conversion: the observances before it were built, and the error discards them.
    measure_conversions(Some(total - 1));
    let failed = VTimeZoneWriter::component_with(&berlin, start, end, counting_conversion);
    let reached = conversions_so_far();
    assert!(
        matches!(failed, Err(crate::content_line::ICalError::ZoneDatabase(_))),
        "a partial definition would claim the zone stops changing where the search stopped, got {failed:?}"
    );
    assert_eq!(
        reached, total,
        "the failure must come on the last conversion of a full definition, not before it"
    );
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

/// A zone that no definition fits is `Ok(None)`; a failed zone-database question is an error. They used to share
/// `None`, so a `VTIMEZONE` whose database lookups failed read as "no such zone", and the caller fell back to the
/// calendar's zone as if the file had said nothing.
#[test]
fn resolver_reports_a_failed_conversion_instead_of_no_match() {
    let resolver =
        TimeZoneResolver::from_calendar(&calendar_of(daylight_definition("Central European Time")));
    // Nothing fits an identifier the database does not know and no definition matches: a real no-match.
    assert_eq!(resolver.zone_for("Nowhere/Special"), Ok(None));

    // The same definition asked with the conversion failing: an error, not `Ok(None)`.
    let failed = resolver.zone_for_with("Central European Time", never_converts);
    assert!(
        matches!(failed, Err(crate::content_line::ICalError::ZoneDatabase(_))),
        "a failed conversion must not read as no match, got {failed:?}"
    );
}

/// When the daylight rules cannot be placed, the resolver must not quietly choose the first zone whose two offsets
/// happen to match: that is a guess, not a match, and it used to be the answer because a failure looked like a
/// non-match in the month check. The failure is reported instead.
#[test]
fn resolver_does_not_fall_back_to_the_first_offset_candidate_on_failure() {
    let definition = daylight_definition("Central European Time");
    let resolver = TimeZoneResolver::from_calendar(&calendar_of(definition));
    // The daylight branch is reached (the definition has a DAYLIGHT observance with a BYMONTH rule), so this is the
    // offset-candidate path, not the fixed-offset fallback.
    let with_database = resolver.zone_for("Central European Time");
    assert!(
        matches!(with_database, Ok(Some(_))),
        "with the real conversion the definition must place, got {with_database:?}"
    );
    let failed = resolver.zone_for_with("Central European Time", never_converts);
    assert!(
        matches!(failed, Err(crate::content_line::ICalError::ZoneDatabase(_))),
        "a failed conversion must not be answered by an offset guess, got {failed:?}"
    );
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

/// A calendar must be left exactly as it was when a zone's definition cannot be written after an earlier one was
/// staged: no half-updated component list, and no zone silently left out of a calendar that still names its `TZID`.
/// The first zone's definition is built in full before the second zone's first question fails, so this is the
/// atomicity the writer promises and not a call that failed before it had anything to lose.
#[test]
fn ensure_time_zones_reports_a_failed_definition_and_leaves_the_calendar_untouched() {
    let _lock = CONVERSION_LOCK
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let berlin = zone("Europe/Berlin");
    let tokyo = zone("Asia/Tokyo");
    let (start, end) = (instant(2026, 1, 1), instant(2027, 1, 1));

    // Positive control: with every conversion succeeding, both definitions are staged and added.
    measure_conversions(None);
    let mut both = fresh_resource();
    both.ensure_time_zones_with(
        &[berlin.clone(), tokyo.clone()],
        start,
        end,
        counting_conversion,
    )
    .expect("the conversion is total");
    conversions_so_far();
    assert_eq!(
        both.calendar.components_named("VTIMEZONE").len(),
        2,
        "the control run must stage both zones, so the counts describe a call that would succeed"
    );

    // How many conversions the first zone's definition takes on its own.
    measure_conversions(None);
    let mut first = fresh_resource();
    first
        .ensure_time_zones_with(
            std::slice::from_ref(&berlin),
            start,
            end,
            counting_conversion,
        )
        .expect("the conversion is total");
    let berlin_conversions = conversions_so_far();
    assert_eq!(first.calendar.components_named("VTIMEZONE").len(), 1);

    // Fail on the second zone's first conversion: the first zone's definition was staged in full, and the error must
    // leave the calendar byte-identical.
    measure_conversions(Some(berlin_conversions));
    let mut resource = fresh_resource();
    let before = resource.clone();
    let before_bytes = resource.serialized();
    let failed = resource.ensure_time_zones_with(
        &[berlin.clone(), tokyo.clone()],
        start,
        end,
        counting_conversion,
    );
    let reached = conversions_so_far();
    assert!(
        matches!(failed, Err(crate::content_line::ICalError::ZoneDatabase(_))),
        "a failed definition must be reported, got {failed:?}"
    );
    assert_eq!(
        reached,
        berlin_conversions + 1,
        "the failure must come after the first zone's definition was staged in full, not before it"
    );
    assert_eq!(
        resource, before,
        "a staged definition must be discarded with the failure, leaving the calendar as it was"
    );
    assert_eq!(
        resource.serialized(),
        before_bytes,
        "the calendar must be byte-identical after the failure"
    );
    assert_eq!(
        resource.calendar.components_named("VTIMEZONE").len(),
        0,
        "a failed definition must not leave a partial calendar"
    );
}
