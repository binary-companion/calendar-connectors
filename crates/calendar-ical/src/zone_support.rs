//! The parts of Foundation's `TimeZone` that `ICalendar` uses and `calendar_core::time::Zone` does not offer:
//! `knownTimeZoneIdentifiers`, `nextDaylightSavingTimeTransition(after:)`, `isDaylightSavingTime(for:)` and
//! `abbreviation(for:)`.

use calendar_core::Timestamp;
use calendar_core::civil;
use calendar_core::time::{Zone, add_seconds};

use crate::content_line::ICalError;
use crate::zone_data::{ABBREVIATIONS, KNOWN_IDENTIFIERS};

/// `TimeZone.knownTimeZoneIdentifiers.sorted().compactMap(TimeZone.init(identifier:))`. The list is the one Foundation
/// reports (`zone_data.rs`), not the zone database's own, so the same zone is picked on every platform.
pub(crate) fn known_zones() -> impl Iterator<Item = Zone> {
    KNOWN_IDENTIFIERS
        .iter()
        .filter_map(|identifier| Zone::named(identifier))
}

/// The most transitions looked at in one search; a zone database with only abbreviation changes ends long before.
const SEARCH_LIMIT: usize = 10_000;

/// `nextDaylightSavingTimeTransition(after:)`. Foundation reports every change of the total offset (a zone that
/// moved its standard time, such as Europe/Moscow in 2011, counts as well); a change of the abbreviation or the
/// daylight flag alone is not one.
///
/// `Ok(None)` is the zone database's own answer that there is no later change of the total offset. A failure to ask
/// the database is an error: it used to share `None` with that answer, which made a stopped search read as a zone
/// whose clocks never change again. `convert` is the conversion to the database's own instant; production passes
/// [`jiff_instant`], and a test passes one that fails to exercise the error path.
pub(crate) fn next_transition(
    zone: &Zone,
    after: Timestamp,
    convert: Convert,
) -> Result<Option<Timestamp>, ICalError> {
    let after = convert(after)?;
    for transition in zone.as_jiff().following(after).take(SEARCH_LIMIT) {
        let at =
            Timestamp::from_nanosecond(transition.timestamp().as_nanosecond()).ok_or_else(drift)?;
        if transition.offset().seconds() != zone.offset_seconds(add_seconds(at, -1.0)) {
            return Ok(Some(at));
        }
    }
    Ok(None)
}

/// The conversion is total: `Timestamp`'s range is the zone database's own range, because `Timestamp::MIN` and
/// `Timestamp::MAX` are `jiff::Timestamp::MIN` and `MAX` unchanged (`calendar_core::time`'s newtype only wraps them,
/// and `the_instant_range_is_the_zone_database_range` pins that). Every instant this crate can name is therefore one
/// the database can be asked about, so this can only fail if those ranges ever drifted apart. It is reported, never
/// papered over with another instant: a substituted epoch would answer about 1970 instead of the instant asked about,
/// and a daylight or transition answer for the wrong instant looks plausible rather than broken.
///
/// `calendar_core::Timestamp` names no Jiff type in its public API, so this is the one place a value in the database's
/// own instant type is built from the instant's nanoseconds.
pub(crate) fn jiff_instant(at: Timestamp) -> Result<jiff::Timestamp, ICalError> {
    jiff::Timestamp::from_nanosecond(at.as_nanosecond()).map_err(|_| drift())
}

/// How this module builds the zone database's view of an instant. A parameter rather than a direct call so a test can
/// inject the failure that cannot happen with [`jiff_instant`].
pub(crate) type Convert = fn(Timestamp) -> Result<jiff::Timestamp, ICalError>;

/// The crate's instant and the zone database's could not be converted into one another. Unreachable today (the
/// ranges are equal, pinned by `the_instant_range_is_the_zone_database_range`); reported so a drift fails loudly
/// instead of being read as "no such transition" or "not in daylight time".
fn drift() -> ICalError {
    ICalError::ZoneDatabase(
        "the instant could not be expressed in the zone database's own range".to_string(),
    )
}

/// The zones whose current rules the main tzdata format writes with "negative" daylight time (standard time in summer,
/// daylight time in winter). Foundation's data is the rearguard form, where the larger offset is the daylight one,
/// and the zone database on Linux may be either; for these zones daylight time is read from the offset, so both agree.
/// Their standard offset is UTC.
const NEGATIVE_DST_ZONES: &[&str] = &[
    "Europe/Dublin",
    "Eire",
    "Africa/Casablanca",
    "Africa/El_Aaiun",
];

/// `isDaylightSavingTime(for:)`. `convert` is as in [`next_transition`].
pub(crate) fn is_daylight_saving(
    zone: &Zone,
    at: Timestamp,
    convert: Convert,
) -> Result<bool, ICalError> {
    if NEGATIVE_DST_ZONES.contains(&zone.identifier()) {
        return Ok(zone.offset_seconds(at) > 0);
    }
    let instant = convert(at)?;
    Ok(zone.as_jiff().to_offset_info(instant).dst().is_dst())
}

/// `abbreviation(for:)` as Foundation answers it for the `en_US` locale: the common North American names where
/// Foundation has them, else `GMT+h` or `GMT+h:mm` (no abbreviation of the zone database is used). The names depend on
/// the locale in Swift; the table is what a Mac set to `en_US` reports. A zone that no longer observes daylight time
/// (Moscow, Sao Paulo, Tehran) is named for its present offset in every period, as Foundation does; "present" is
/// read from 2030, since this crate reads no clock.
pub(crate) fn abbreviation(
    zone: &Zone,
    at: Timestamp,
    convert: Convert,
) -> Result<String, ICalError> {
    let identifier = zone.identifier();
    if let Ok(index) = ABBREVIATIONS.binary_search_by(|(id, _, _)| (*id).cmp(identifier)) {
        let (_, standard, daylight) = ABBREVIATIONS[index];
        // A failed lookup is reported rather than answered from the table: the table's name would claim a daylight
        // state the database was not asked about. The offset-derived names below need no such lookup.
        let name = match is_daylight_saving(zone, at, convert)? {
            true => daylight,
            false => standard,
        };
        if !name.is_empty() {
            return Ok(name.to_string());
        }
    }
    // Foundation models Morocco's Ramadan clock change as daylight time; the zone database's forecast for 2030 does not.
    if identifier == "Africa/Casablanca" || identifier == "Africa/El_Aaiun" {
        return Ok(generic_abbreviation(zone.offset_seconds(at)));
    }
    let winter = civil::date_from(2030, 1, 15, 12, 0, 0, &Zone::utc());
    let summer = civil::date_from(2030, 7, 15, 12, 0, 0, &Zone::utc());
    if let (Some(winter), Some(summer)) = (winter, summer) {
        let (current, other) = (zone.offset_seconds(winter), zone.offset_seconds(summer));
        if current == other {
            return Ok(generic_abbreviation(current));
        }
    }
    Ok(generic_abbreviation(zone.offset_seconds(at)))
}

/// `GMT+h` or `GMT+h:mm`, the offset rounded to the nearest minute (`GMT+1:31` for 5,445 s); `GMT+0` at zero.
fn generic_abbreviation(seconds: i32) -> String {
    if seconds == 0 {
        return "GMT+0".to_string();
    }
    let minutes = (seconds.unsigned_abs() + 30) / 60;
    if minutes == 0 {
        return "GMT".to_string();
    }
    let sign = if seconds > 0 { '+' } else { '-' };
    let (hours, minutes) = (minutes / 60, minutes % 60);
    if minutes == 0 {
        format!("GMT{sign}{hours}")
    } else {
        format!("GMT{sign}{hours}:{minutes:02}")
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::{generic_abbreviation, is_daylight_saving, jiff_instant, next_transition};
    use calendar_core::Timestamp;
    use calendar_core::time::Zone;

    /// The conversion this module relies on is total, so its `Option` never carries a substitute instant. `Timestamp`
    /// wraps a `jiff::Timestamp`, so a value outside that range cannot be built; the ends of the range and the epoch
    /// all convert, which is what lets the call sites treat `None` as "the ranges drifted" and stop rather than answer
    /// about 1970.
    #[test]
    fn every_timestamp_converts_to_the_zone_database_instant() {
        for at in [
            Timestamp::MIN,
            Timestamp::MAX,
            Timestamp::UNIX_EPOCH,
            Timestamp::from_nanosecond(Timestamp::MIN.as_nanosecond() + 1).unwrap(),
            Timestamp::from_nanosecond(Timestamp::MAX.as_nanosecond() - 1).unwrap(),
        ] {
            let converted =
                jiff_instant(at).expect("the ranges are the same; every instant converts");
            assert_eq!(converted.as_nanosecond(), at.as_nanosecond());
        }
    }

    /// A lookup answers about the instant it was given. The zone database is asked at `Timestamp::MIN` itself, not at a
    /// substituted epoch: Europe/London's first offset change is 1847, and the epoch has none until 1916.
    #[test]
    fn lookups_are_asked_about_the_instant_given() {
        let london = Zone::named("Europe/London").unwrap();
        let first = next_transition(&london, Timestamp::MIN, jiff_instant)
            .expect("the conversion is total")
            .expect("London changes offset in 1847");
        assert_eq!(first.to_string(), "1847-12-01T00:01:15Z");
        assert!(first < Timestamp::UNIX_EPOCH, "the epoch would answer 1916");
        assert_eq!(
            is_daylight_saving(&london, Timestamp::UNIX_EPOCH, jiff_instant),
            Ok(false)
        );
    }

    /// `TimeZone(secondsFromGMT:).abbreviation(for:)`, read from Foundation (macOS 27, `en_US`).
    #[test]
    fn generic_names_round_to_the_minute_like_foundation() {
        for (seconds, name) in [
            (29, "GMT"),
            (30, "GMT+0:01"),
            (89, "GMT+0:01"),
            (90, "GMT+0:02"),
            (3599, "GMT+1"),
            (3630, "GMT+1:01"),
            (5429, "GMT+1:30"),
            (5430, "GMT+1:31"),
            (5445, "GMT+1:31"),
            (-29, "GMT"),
            (-30, "GMT-0:01"),
            (-5445, "GMT-1:31"),
            (-5430, "GMT-1:31"),
            (-5429, "GMT-1:30"),
            (64800, "GMT+18"),
            (-12600, "GMT-3:30"),
        ] {
            assert_eq!(generic_abbreviation(seconds), name, "{seconds} s");
        }
    }

    /// A conversion to the database's instant that always fails, standing in for a range drift that cannot happen
    /// today. It is the only way to reach the error path, so the tests below use it to prove the failure is reported
    /// rather than shared with the database's normal answers.
    fn never_converts(_at: Timestamp) -> Result<jiff::Timestamp, crate::content_line::ICalError> {
        Err(crate::content_line::ICalError::ZoneDatabase(
            "injected: the conversion failed".to_string(),
        ))
    }

    /// A zone with no later transition answers `Ok(None)`; a failed conversion answers an error. The two used to be
    /// the same `None`, so a stopped search read as "this zone never changes its clocks again".
    #[test]
    fn a_failed_conversion_is_not_the_answer_that_there_is_no_transition() {
        let tokyo = Zone::named("Asia/Tokyo").unwrap();
        // Tokyo has no total-offset change after the epoch; the database says so, and that is not an error.
        assert_eq!(
            next_transition(&tokyo, Timestamp::UNIX_EPOCH, jiff_instant),
            Ok(None)
        );
        // The same question, with the conversion failing, is an error and not `Ok(None)`.
        let failed = next_transition(&tokyo, Timestamp::UNIX_EPOCH, never_converts);
        assert!(
            matches!(failed, Err(crate::content_line::ICalError::ZoneDatabase(_))),
            "a failed conversion must not read as no transition, got {failed:?}"
        );
    }

    /// A time that is not in daylight time answers `Ok(false)`; a failed conversion answers an error, so a DST
    /// question the database could not answer is never reported as "standard time".
    #[test]
    fn a_failed_conversion_is_not_the_answer_that_time_is_not_daylight() {
        let london = Zone::named("Europe/London").unwrap();
        assert_eq!(
            is_daylight_saving(&london, Timestamp::UNIX_EPOCH, jiff_instant),
            Ok(false)
        );
        let failed = is_daylight_saving(&london, Timestamp::UNIX_EPOCH, never_converts);
        assert!(
            matches!(failed, Err(crate::content_line::ICalError::ZoneDatabase(_))),
            "a failed conversion must not read as standard time, got {failed:?}"
        );
    }
}
