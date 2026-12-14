//! Port of `TimeZoneResolver.swift`.

use std::collections::{BTreeMap, BTreeSet};

use calendar_core::Timestamp;
use calendar_core::all_day::AllDay;
use calendar_core::civil;
use calendar_core::time::Zone;
use calendar_core::windows_time_zones::WindowsTimeZones;

use crate::component::ICalComponent;
use crate::content_line::{ICalError, is_whitespace};
use crate::grapheme::{characters, drop_first, is, prefix, split};
use crate::ical_values::ICalDateValue;
use crate::zone_support::{
    Convert, is_daylight_saving, jiff_instant, known_zones, next_transition,
};

/// Turns a `TZID` into a `Zone`: an IANA id; the IANA id inside a path-style id (`/mozilla.org/.../America/New_York`);
/// a Windows name; the file's own `VTIMEZONE` (its `X-LIC-LOCATION`, else the zone Foundation knows with the same
/// offsets and transition months, else a fixed offset). `None` when nothing fits.
#[derive(Clone, Debug, Default)]
pub struct TimeZoneResolver {
    definitions: BTreeMap<String, ICalComponent>,
}

/// The zone a `TZID` names on its own: an IANA id, the IANA id inside a path-style id, or a Windows name. Total: it
/// asks the zone database nothing and reads no `VTIMEZONE`.
fn zone_by_name(tzid: &str) -> Option<Zone> {
    let id = tzid.trim_matches(is_whitespace);
    if let Some(zone) = Zone::named(id) {
        return Some(zone);
    }
    let parts = split(id, '/');
    if parts.len() > 1 {
        for start in 1..parts.len() {
            if let Some(zone) = Zone::named(&parts[start..].join("/")) {
                return Some(zone);
            }
        }
    }
    WindowsTimeZones::time_zone_for(id)
}

impl TimeZoneResolver {
    /// Swift `init()`.
    pub fn new() -> TimeZoneResolver {
        TimeZoneResolver::default()
    }

    /// Swift `init(calendar:)`.
    pub fn from_calendar(calendar: &ICalComponent) -> TimeZoneResolver {
        let mut found = BTreeMap::new();
        for definition in calendar.components_named("VTIMEZONE") {
            if let Some(id) = definition.property("TZID") {
                found.insert(id.value.clone(), definition.clone());
            }
        }
        TimeZoneResolver { definitions: found }
    }

    /// Swift `zone(for:)`.
    /// `Ok(None)` when nothing fits (an unknown `TZID`); an error when a fitting `VTIMEZONE` exists but the zone
    /// database could not be asked to place it. The two used to share `None`, which made an unreadable definition look
    /// like an absent one and let a caller fall back as if the file said nothing.
    pub fn zone_for(&self, tzid: &str) -> Result<Option<Zone>, ICalError> {
        self.zone_for_with(tzid, jiff_instant)
    }

    /// [`zone_for`](TimeZoneResolver::zone_for) with the conversion to the database's instant supplied, so the failure
    /// path (unreachable with [`jiff_instant`], because both ranges are one) can be exercised by a test.
    pub(crate) fn zone_for_with(
        &self,
        tzid: &str,
        convert: Convert,
    ) -> Result<Option<Zone>, ICalError> {
        if let Some(zone) = zone_by_name(tzid) {
            return Ok(Some(zone));
        }
        if let Some(definition) = self.definitions.get(tzid.trim_matches(is_whitespace)) {
            return TimeZoneResolver::zone_matching_with(definition, convert);
        }
        Ok(None)
    }

    /// A zone chosen by name alone: the IANA identifier, the identifier inside a path-style one, or a Windows name.
    /// This never consults the zone database, so it is total; it is what a caller wants when it holds only a
    /// `TZID` and must not read the file's own `VTIMEZONE` (an empty resolver's `zone_for` is the same lookup, but
    /// this says so at the call site instead of discarding a `Result`).
    pub fn zone_for_name_only(tzid: &str) -> Option<Zone> {
        zone_by_name(tzid)
    }

    /// The instant a value names. Floating times and dates are read in `zone`; an unknown TZID too. `Ok(None)` is a
    /// value that names no instant (a date outside the range, a local time the zone cannot place); a zone database
    /// failure is an error, so an unreadable `VTIMEZONE` is never quietly read as the calendar's zone instead.
    pub fn date(
        &self,
        value: &ICalDateValue,
        floating: &Zone,
    ) -> Result<Option<Timestamp>, ICalError> {
        self.date_with(value, floating, jiff_instant)
    }

    /// [`date`](TimeZoneResolver::date) with the conversion supplied, so a test can inject a failure.
    pub(crate) fn date_with(
        &self,
        value: &ICalDateValue,
        floating: &Zone,
        convert: Convert,
    ) -> Result<Option<Timestamp>, ICalError> {
        match value {
            ICalDateValue::Date(day) => Ok(AllDay::start_of_day(day, floating)),
            ICalDateValue::Utc(instant) => Ok(Some(*instant)),
            ICalDateValue::Local { local, tzid } => {
                let resolved = match tzid {
                    Some(tzid) => match self.zone_for_with(tzid, convert)? {
                        Some(zone) => zone,
                        None => floating.clone(),
                    },
                    None => floating.clone(),
                };
                Ok(civil::date_from(
                    local.date.year,
                    local.date.month,
                    local.date.day,
                    local.hour,
                    local.minute,
                    local.second,
                    &resolved,
                ))
            }
        }
    }

    /// The zone to show a value in: its TZID's zone, UTC for a UTC value, `fallback` for floating times and dates.
    /// A zone database failure is an error, not a fall back to `fallback`.
    pub fn display_zone(&self, value: &ICalDateValue, fallback: &Zone) -> Result<Zone, ICalError> {
        self.display_zone_with(value, fallback, jiff_instant)
    }

    /// [`display_zone`](TimeZoneResolver::display_zone) with the conversion supplied, so a test can inject a failure.
    pub(crate) fn display_zone_with(
        &self,
        value: &ICalDateValue,
        fallback: &Zone,
        convert: Convert,
    ) -> Result<Zone, ICalError> {
        match value {
            ICalDateValue::Utc(_) => Ok(Zone::utc()),
            ICalDateValue::Local {
                tzid: Some(tzid), ..
            } => Ok(self
                .zone_for_with(tzid, convert)?
                .unwrap_or_else(|| fallback.clone())),
            ICalDateValue::Local { tzid: None, .. } | ICalDateValue::Date(_) => {
                Ok(fallback.clone())
            }
        }
    }

    // MARK: VTIMEZONE matching

    fn zone_matching_with(
        definition: &ICalComponent,
        convert: Convert,
    ) -> Result<Option<Zone>, ICalError> {
        if let Some(location) = definition.property("X-LIC-LOCATION")
            && let Some(zone) = Zone::named(&location.value)
        {
            return Ok(Some(zone));
        }
        let observances: Vec<&ICalComponent> = definition
            .components
            .iter()
            .filter(|c| c.name == "STANDARD" || c.name == "DAYLIGHT")
            .collect();
        // `max(by:)` keeps the first of equal elements.
        let latest = |kind: &str| -> Option<&ICalComponent> {
            fn dtstart(c: &ICalComponent) -> &str {
                c.property("DTSTART")
                    .map(|p| p.value.as_str())
                    .unwrap_or("")
            }
            let mut best: Option<&ICalComponent> = None;
            for observance in observances.iter().copied().filter(|c| c.name == kind) {
                best = match best {
                    Some(current) if dtstart(current) >= dtstart(observance) => Some(current),
                    _ => Some(observance),
                };
            }
            best
        };
        let Some(standard) = latest("STANDARD") else {
            return Ok(None);
        };
        let Some(standard_offset) =
            TimeZoneResolver::offset(standard.property("TZOFFSETTO").map(|p| p.value.as_str()))
        else {
            return Ok(None);
        };
        let daylight = latest("DAYLIGHT");
        let daylight_offset = daylight.and_then(|d| {
            TimeZoneResolver::offset(d.property("TZOFFSETTO").map(|p| p.value.as_str()))
        });
        let year = std::cmp::max(
            2000,
            prefix(
                standard
                    .property("DTSTART")
                    .map(|p| p.value.as_str())
                    .unwrap_or("2000"),
                4,
            )
            .parse::<i64>()
            .unwrap_or(2000),
        );
        let utc = Zone::utc();
        let (Some(january), Some(july)) = (
            civil::date_from(year, 1, 15, 12, 0, 0, &utc),
            civil::date_from(year, 7, 15, 12, 0, 0, &utc),
        ) else {
            return Ok(None);
        };
        let mut wanted: BTreeSet<i64> = BTreeSet::new();
        wanted.insert(standard_offset);
        if let Some(offset) = daylight_offset {
            wanted.insert(offset);
        }
        let candidates: Vec<Zone> = known_zones()
            .filter(|zone| {
                let seen: BTreeSet<i64> = [
                    i64::from(zone.offset_seconds(january)),
                    i64::from(zone.offset_seconds(july)),
                ]
                .into_iter()
                .collect();
                seen == wanted
            })
            .collect();
        if let Some(daylight) = daylight
            && let Some(months) = TimeZoneResolver::transition_months_of_rules(daylight, standard)
            && let Some(start) = civil::date_from(year, 1, 1, 0, 0, 0, &utc)
        {
            // A candidate whose transitions could not be read is not a candidate: only a zone whose months were read
            // and match may be chosen. A failure to ask the database is a failure, not a non-match, so it cannot
            // silently promote the first offset candidate below.
            for zone in &candidates {
                if TimeZoneResolver::transition_months_of_zone_with(zone, start, convert)?
                    == Some(months)
                {
                    return Ok(Some(zone.clone()));
                }
            }
        }
        Ok(candidates
            .into_iter()
            .next()
            .or_else(|| i32::try_from(standard_offset).ok().and_then(Zone::fixed)))
    }

    /// `+HHMM`, `-HHMM` or `+HHMMSS` in seconds.
    pub(crate) fn offset(text: Option<&str>) -> Option<i64> {
        let text = text?;
        let chars: Vec<&str> = characters(text).collect();
        if !(chars.len() == 5 || chars.len() == 7) {
            return None;
        }
        let sign = chars[0];
        if !(is(sign, '+') || is(sign, '-')) {
            return None;
        }
        let digits = &chars[1..];
        if !digits
            .iter()
            .all(|c| c.len() == 1 && c.as_bytes()[0].is_ascii_digit())
        {
            return None;
        }
        let number = |from: usize, to: usize| digits[from..to].concat().parse::<i64>().ok();
        let hours = number(0, 2)?;
        let minutes = number(2, 4)?;
        let seconds = if digits.len() == 6 { number(4, 6)? } else { 0 };
        Some((if is(sign, '-') { -1 } else { 1 }) * (hours * 3600 + minutes * 60 + seconds))
    }

    /// The months daylight time starts and ends in, from the observances' `RRULE:...;BYMONTH=` (or their `DTSTART`).
    fn transition_months_of_rules(
        daylight: &ICalComponent,
        standard: &ICalComponent,
    ) -> Option<[i64; 2]> {
        fn month(observance: &ICalComponent) -> Option<i64> {
            if let Some(rule) = observance.property("RRULE")
                && let Some(part) = split(&rule.value, ';')
                    .into_iter()
                    .find(|part| part.to_uppercase().starts_with("BYMONTH="))
            {
                return drop_first(part, 8).parse().ok();
            }
            let dtstart = observance.property("DTSTART")?;
            prefix(drop_first(&dtstart.value, 4), 2).parse().ok()
        }
        Some([month(daylight)?, month(standard)?])
    }

    fn transition_months_of_zone_with(
        zone: &Zone,
        start: Timestamp,
        convert: Convert,
    ) -> Result<Option<[i64; 2]>, ICalError> {
        let Some(first) = next_transition(zone, start, convert)? else {
            return Ok(None);
        };
        let Some(second) = next_transition(zone, first, convert)? else {
            return Ok(None);
        };
        let (a, b) = if is_daylight_saving(zone, first, convert)? {
            (first, second)
        } else {
            (second, first)
        };
        let utc = Zone::utc();
        Ok(Some([
            civil::components(a, &utc).month,
            civil::components(b, &utc).month,
        ]))
    }
}
