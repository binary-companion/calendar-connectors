//! Foundation-style zone queries used by `ICalendar`:
//! `knownTimeZoneIdentifiers`, `nextDaylightSavingTimeTransition(after:)`, `isDaylightSavingTime(for:)` and
//! `abbreviation(for:)`. The zone itself answers the transition and daylight questions through its owned
//! operations (`Zone::next_transition`, `Zone::is_dst`), so this module adds only Foundation's reading of them
//! (the negative-DST override and the abbreviation table).

use calendar_core::Timestamp;
use calendar_core::civil;
use calendar_core::time::Zone;

use crate::zone_data::{ABBREVIATIONS, KNOWN_IDENTIFIERS};

/// `TimeZone.knownTimeZoneIdentifiers.sorted().compactMap(TimeZone.init(identifier:))`. The list is the one Foundation
/// reports (`zone_data.rs`), not the zone database's own, so the same zone is picked on every platform.
pub(crate) fn known_zones() -> impl Iterator<Item = Zone> {
    KNOWN_IDENTIFIERS
        .iter()
        .filter_map(|identifier| Zone::named(identifier))
}

/// `nextDaylightSavingTimeTransition(after:)`: the first change of the total offset strictly after `after`, asked
/// through the zone's owned, total operation. `None` is the zone database's own answer that there is no later
/// change; there is no bridge left to fail, because the instant range is the database's own.
pub(crate) fn next_transition(zone: &Zone, after: Timestamp) -> Option<Timestamp> {
    zone.next_transition(after).map(|transition| transition.at)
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

/// `isDaylightSavingTime(for:)`, with Foundation's reading of the negative-DST zones.
pub(crate) fn is_daylight_saving(zone: &Zone, at: Timestamp) -> bool {
    if NEGATIVE_DST_ZONES.contains(&zone.identifier()) {
        return zone.offset_seconds(at) > 0;
    }
    zone.is_dst(at)
}

/// `abbreviation(for:)` as Foundation answers it for the `en_US` locale: the common North American names where
/// Foundation has them, else `GMT+h` or `GMT+h:mm` (no abbreviation of the zone database is used). The names depend on
/// the locale in Swift; the table is what a Mac set to `en_US` reports. A zone that no longer observes daylight time
/// (Moscow, Sao Paulo, Tehran) is named for its present offset in every period, as Foundation does; "present" is
/// read from 2030, since this crate reads no clock.
pub(crate) fn abbreviation(zone: &Zone, at: Timestamp) -> String {
    let identifier = zone.identifier();
    if let Ok(index) = ABBREVIATIONS.binary_search_by(|(id, _, _)| (*id).cmp(identifier)) {
        let (_, standard, daylight) = ABBREVIATIONS[index];
        let name = match is_daylight_saving(zone, at) {
            true => daylight,
            false => standard,
        };
        if !name.is_empty() {
            return name.to_string();
        }
    }
    // Foundation models Morocco's Ramadan clock change as daylight time; the zone database's forecast for 2030 does not.
    if identifier == "Africa/Casablanca" || identifier == "Africa/El_Aaiun" {
        return generic_abbreviation(zone.offset_seconds(at));
    }
    let winter = civil::date_from(2030, 1, 15, 12, 0, 0, &Zone::utc());
    let summer = civil::date_from(2030, 7, 15, 12, 0, 0, &Zone::utc());
    if let (Some(winter), Some(summer)) = (winter, summer) {
        let (current, other) = (zone.offset_seconds(winter), zone.offset_seconds(summer));
        if current == other {
            return generic_abbreviation(current);
        }
    }
    generic_abbreviation(zone.offset_seconds(at))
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
    use super::{generic_abbreviation, is_daylight_saving, next_transition};
    use calendar_core::Timestamp;
    use calendar_core::time::Zone;

    /// A lookup answers about the instant it was given. The zone database is asked at `Timestamp::MIN` itself, not at a
    /// substituted epoch: Europe/London's first offset change is 1847, and the epoch has none until 1916.
    #[test]
    fn lookups_are_asked_about_the_instant_given() {
        let london = Zone::named("Europe/London").unwrap();
        let first =
            next_transition(&london, Timestamp::MIN).expect("London changes offset in 1847");
        assert_eq!(first.to_string(), "1847-12-01T00:01:15Z");
        assert!(first < Timestamp::UNIX_EPOCH, "the epoch would answer 1916");
        assert!(!is_daylight_saving(&london, Timestamp::UNIX_EPOCH));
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

    /// A zone with no total-offset change after the epoch answers `None`: that is the database's own answer, asked
    /// through the zone's total operation (no bridge failure exists to distinguish from it any more).
    #[test]
    fn a_transitionless_zone_answers_none() {
        let tokyo = Zone::named("Asia/Tokyo").unwrap();
        assert_eq!(next_transition(&tokyo, Timestamp::UNIX_EPOCH), None);
    }
}
