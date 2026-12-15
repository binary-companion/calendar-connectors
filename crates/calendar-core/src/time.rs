//! Instants, zones and intervals with Foundation's semantics (conventions section 4).

use std::cmp::Ordering;
use std::fmt;
use std::future::Future;
use std::hash::{Hash, Hasher};
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use jiff::Timestamp as JiffTimestamp;
use jiff::fmt::temporal::DateTimeParser;
use jiff::tz::{Offset, TimeZone};

use crate::failure::Outcome;

/// Swift's `now: @Sendable () -> Date` parameters.
pub type Now = Arc<dyn Fn() -> Timestamp + Send + Sync>;

/// An instant on the UTC timeline: Swift's `Date`, as a signed epoch instant with nanosecond precision.
///
/// The backing type is private and no accessor names it, so callers can depend on this crate for time without also
/// depending on the library underneath. Its accessors follow Jiff's `Timestamp`: whole seconds truncated toward zero
/// plus a signed fractional remainder, so one nanosecond before the epoch is `(0, -1)` and not `(-1, 999_999_999)`.
/// Ordering, hashing, display, parsing and serde all follow the instant, and the wire form is Jiff's RFC 3339 text,
/// which is what this crate already writes.
#[derive(Clone, Copy)]
pub struct Timestamp {
    instant: JiffTimestamp,
}

impl Timestamp {
    /// The Unix epoch, 1970-01-01T00:00:00Z.
    pub const UNIX_EPOCH: Timestamp = Timestamp {
        instant: JiffTimestamp::UNIX_EPOCH,
    };

    /// The earliest instant this type can name (`-009999-01-02T01:59:59Z`).
    pub const MIN: Timestamp = Timestamp {
        instant: JiffTimestamp::MIN,
    };

    /// The latest instant this type can name (`9999-12-30T22:00:00.999999999Z`).
    pub const MAX: Timestamp = Timestamp {
        instant: JiffTimestamp::MAX,
    };

    /// The instant `second` whole seconds from the Unix epoch; `None` outside the instant range.
    pub fn from_second(second: i64) -> Option<Timestamp> {
        JiffTimestamp::from_second(second)
            .ok()
            .map(Timestamp::from_jiff)
    }

    /// The instant `millisecond` whole milliseconds from the Unix epoch; `None` outside the instant range.
    pub fn from_millisecond(millisecond: i64) -> Option<Timestamp> {
        JiffTimestamp::from_millisecond(millisecond)
            .ok()
            .map(Timestamp::from_jiff)
    }

    /// The instant `nanosecond` nanoseconds from the Unix epoch; `None` outside the instant range.
    pub fn from_nanosecond(nanosecond: i128) -> Option<Timestamp> {
        JiffTimestamp::from_nanosecond(nanosecond)
            .ok()
            .map(Timestamp::from_jiff)
    }

    /// The instant `second` whole seconds and `nanosecond` fractional nanoseconds from the Unix epoch. The signs need
    /// not agree; a mixed pair is normalized like Jiff does, so `(-1, 999_999_999)` is the same instant as `(0, -1)`.
    /// `None` when the nanoseconds are outside `-999_999_999..=999_999_999` or the pair falls outside the instant
    /// range.
    pub fn from_parts(second: i64, nanosecond: i32) -> Option<Timestamp> {
        JiffTimestamp::new(second, nanosecond)
            .ok()
            .map(Timestamp::from_jiff)
    }

    /// `second` whole seconds since the Unix epoch, truncated toward zero.
    pub fn as_second(&self) -> i64 {
        self.instant.as_second()
    }

    /// The fractional second: the signed remainder, in nanoseconds, that [`Timestamp::as_second`] truncated away.
    /// Negative before the epoch, zero when the instant sits on a whole second.
    pub fn subsec_nanosecond(&self) -> i32 {
        self.instant.subsec_nanosecond()
    }

    /// Whole milliseconds since the Unix epoch, truncated toward zero.
    pub fn as_millisecond(&self) -> i64 {
        self.instant.as_millisecond()
    }

    /// Nanoseconds since the Unix epoch, signed and lossless.
    pub fn as_nanosecond(&self) -> i128 {
        self.instant.as_nanosecond()
    }

    /// A `SystemTime` naming this instant. `None` when the host's `SystemTime` cannot hold it: the instant is outside
    /// its range, or its resolution (100 ns on Windows, 1 ns on Unix) cannot name this instant exactly. It is never
    /// rounded to a coarser instant.
    ///
    /// The `SystemTime` is built with checked `UNIX_EPOCH` arithmetic from this instant's signed nanosecond count,
    /// never by delegating the conversion, so an instant the host clock cannot name is refused rather than panicking.
    /// A Windows `SystemTime` counts 100 ns ticks from 1601, so anything before then (and anything off its 100 ns
    /// grid) is `None` there; a Unix `SystemTime` is signed seconds and names the whole instant range at 1 ns.
    pub fn as_system_time(&self) -> Option<SystemTime> {
        let nanos = self.as_nanosecond();
        let magnitude = nanos.unsigned_abs();
        let seconds = u64::try_from(magnitude / 1_000_000_000).ok()?;
        let subsec = u32::try_from(magnitude % 1_000_000_000).ok()?;
        let duration = Duration::new(seconds, subsec);
        let system = if nanos < 0 {
            SystemTime::UNIX_EPOCH.checked_sub(duration)?
        } else {
            SystemTime::UNIX_EPOCH.checked_add(duration)?
        };
        // Refuse an instant the host clock rounded to a coarser tick (Windows resolves to 100 ns) instead of handing
        // back a different instant.
        (JiffTimestamp::try_from(system).ok()? == self.instant).then_some(system)
    }

    /// The instant `system` names. `None` when it falls outside the instant range.
    pub fn from_system_time(system: SystemTime) -> Option<Timestamp> {
        JiffTimestamp::try_from(system)
            .ok()
            .map(Timestamp::from_jiff)
    }

    /// The instant an RFC 3339 timestamp string names (an offset other than `Z` resolves to its UTC instant).
    /// Returns `None` for invalid text or an instant outside [`Timestamp::MIN`] through [`Timestamp::MAX`].
    ///
    /// Release builds of the previous Jiff version (0.2.42) parsed instants less than one second below the documented
    /// minimum (`-009999-01-02T01:59:59Z`). Debug builds panicked on those inputs, and named-zone queries on those
    /// instants panicked. Connector 3 rejects that interval rather than silently shifting the instant.
    pub fn parse(text: &str) -> Option<Timestamp> {
        parse_instant(text.as_bytes()).ok()
    }

    /// The instant `seconds` seconds from this one, rounded to the nearest nanosecond, or [`InstantOutOfRange`] when the
    /// result leaves the range of `Timestamp`. [`add_seconds`] is the same arithmetic with the overflow saturating at
    /// [`Timestamp::MIN`] or [`Timestamp::MAX`] instead; this is the checked form for a caller that must not silently
    /// land on a bound.
    ///
    /// A NaN leaves the instant unchanged, as [`add_seconds`] does.
    pub fn checked_add_seconds(self, seconds: f64) -> Result<Timestamp, InstantOutOfRange> {
        if seconds.is_nan() {
            return Ok(self);
        }
        let total = self.saturating_nanosecond_sum(seconds);
        match Timestamp::from_nanosecond(total) {
            Some(sum) => Ok(sum),
            // The failed sum is the one place the direction is read, so the error cannot disagree with the attempt.
            None => Err(InstantOutOfRange {
                instant: self,
                seconds,
                below_min: total < Timestamp::MIN.as_nanosecond(),
            }),
        }
    }

    /// The nanosecond count `seconds` seconds from this instant, saturating instead of leaving `i128`. Both the checked
    /// and the saturating arithmetic go through here, so they round and add in exactly one way.
    fn saturating_nanosecond_sum(self, seconds: f64) -> i128 {
        // `round` saturates an out-of-range `f64` to a huge magnitude, and the cast to `i128` saturates too, so the
        // sum cannot overflow and an infinity is simply past the bound.
        let nanos = (seconds * 1e9).round() as i128;
        self.as_nanosecond().saturating_add(nanos)
    }

    /// Wraps the backing library's value, for this module's own conversions.
    fn from_jiff(instant: JiffTimestamp) -> Timestamp {
        Timestamp { instant }
    }
}

impl PartialEq for Timestamp {
    fn eq(&self, other: &Timestamp) -> bool {
        self.instant == other.instant
    }
}

impl Eq for Timestamp {}

impl PartialOrd for Timestamp {
    fn partial_cmp(&self, other: &Timestamp) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Timestamp {
    fn cmp(&self, other: &Timestamp) -> Ordering {
        self.instant.cmp(&other.instant)
    }
}

impl Hash for Timestamp {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.instant.hash(state);
    }
}

/// [`Timestamp::checked_add_seconds`] could not add `seconds` to an instant without leaving the range of
/// [`Timestamp`]. Carries the operands so a host can report them; names no backing-library type.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InstantOutOfRange {
    instant: Timestamp,
    seconds: f64,
    below_min: bool,
}

impl InstantOutOfRange {
    // No constructor is public: only a failed `checked_add_seconds` may report this, so no caller can invent an error
    // for a move that would have succeeded. The fields are built at that one site from the sum it already computed.

    /// The instant the move started from.
    pub fn instant(&self) -> Timestamp {
        self.instant
    }

    /// The number of seconds that was added.
    pub fn seconds(&self) -> f64 {
        self.seconds
    }

    /// True when the result left the range below [`Timestamp::MIN`]; false when it left it above [`Timestamp::MAX`].
    pub fn below_min(&self) -> bool {
        self.below_min
    }
}

impl fmt::Display for InstantOutOfRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the instant leaves the range of Timestamp")
    }
}

impl std::error::Error for InstantOutOfRange {}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.instant.fmt(f)
    }
}

impl fmt::Debug for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.instant.fmt(f)
    }
}

/// An in-range instant encodes as its RFC 3339 text, retaining the previous `jiff::Timestamp` wire format.
impl Serialize for Timestamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.instant.serialize(serializer)
    }
}

/// Decodes RFC 3339 text with the same range checks as [`Timestamp::parse`].
///
/// Release builds of the previous Jiff version (0.2.42) decoded instants less than one second below the documented
/// minimum (`-009999-01-02T01:59:59Z`). Debug builds panicked on those inputs, and named-zone queries on those
/// instants panicked. Connector 3 returns a deserialization error for that interval rather than silently shifting
/// the instant.
impl<'de> Deserialize<'de> for Timestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Timestamp, D::Error> {
        struct TimestampVisitor;

        impl Visitor<'_> for TimestampVisitor {
            type Value = Timestamp;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a timestamp string")
            }

            fn visit_bytes<E: de::Error>(self, value: &[u8]) -> Result<Timestamp, E> {
                parse_instant(value).map_err(E::custom)
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<Timestamp, E> {
                self.visit_bytes(value.as_bytes())
            }
        }

        deserializer.deserialize_str(TimestampVisitor)
    }
}

fn parse_instant(input: &[u8]) -> Result<Timestamp, jiff::Error> {
    static PARSER: DateTimeParser = DateTimeParser::new();

    // Jiff 1.1 applies fractional UTC offsets exactly; 0.2 rounded them to whole seconds. Keep the
    // old interpretation on read, including rounding before checking the resulting instant's range.
    let prefix = input.split(|&b| b == b'[').next().unwrap_or_default();
    let has_fractional_offset = prefix
        .splitn(2, |b| matches!(b, b'T' | b't' | b' '))
        .nth(1)
        .and_then(|time| time.splitn(2, |b| matches!(b, b'+' | b'-')).nth(1))
        .is_some_and(|offset| offset.iter().any(|b| matches!(b, b'.' | b',')));
    let instant = if has_fractional_offset {
        // Validate the full text, but don't interpret its annotations: the numeric offset alone
        // names the instant. `Pieces` still rounds numeric offsets as Jiff 0.2 did.
        let civil = PARSER.parse_datetime(input)?;
        let offset = PARSER.parse_pieces(prefix)?.offset().ok_or_else(|| {
            jiff::Error::from_args(format_args!("a timestamp requires a UTC offset"))
        })?;
        offset.to_numeric_offset().to_timestamp(civil)?
    } else {
        PARSER.parse_timestamp(input)?
    };
    Ok(Timestamp::from_jiff(instant))
}

/// Swift's `Sleeper` (`(Duration) async throws -> Void`) parameters, in seconds. The engine passes one built on its
/// clock; tests pass one that returns at once and records the durations.
pub type Sleeper =
    Arc<dyn Fn(f64) -> Pin<Box<dyn Future<Output = Outcome<()>> + Send>> + Send + Sync>;

/// Foundation's limit for `TimeZone(secondsFromGMT:)`: 18 hours either side of GMT.
const MAX_FIXED_OFFSET_SECONDS: i32 = 18 * 3600;

/// Identifiers in `vectors/zones/known.json` and `vectors/zones/windows-names.json` that a zone database without the legacy "backward" links (the system
/// database of current Linux images) lacks, each with the zone it is a link to. Only used when the direct lookup
/// fails, so macOS and the bundled Windows database never reach it; the identifier a [`Zone`] reports stays the
/// spelling asked for.
const ALIASES: &[(&str, &str)] = &[
    ("America/Buenos_Aires", "America/Argentina/Buenos_Aires"),
    ("America/Godthab", "America/Nuuk"),
    ("America/Indianapolis", "America/Indiana/Indianapolis"),
    ("Antarctica/South_Pole", "Pacific/Auckland"),
    ("Asia/Calcutta", "Asia/Kolkata"),
    ("Asia/Choibalsan", "Asia/Ulaanbaatar"),
    ("Asia/Katmandu", "Asia/Kathmandu"),
    ("Asia/Rangoon", "Asia/Yangon"),
    ("EST", "America/Panama"),
    ("Europe/Kiev", "Europe/Kyiv"),
    ("Europe/Uzhgorod", "Europe/Kyiv"),
    ("Europe/Zaporozhye", "Europe/Kyiv"),
    ("GMT0", "GMT"),
    ("PST8PDT", "America/Los_Angeles"),
    ("Pacific/Enderbury", "Pacific/Kanton"),
    ("Pacific/Ponape", "Pacific/Pohnpei"),
    ("Pacific/Truk", "Pacific/Chuuk"),
    ("US/Central", "America/Chicago"),
    ("US/Eastern", "America/New_York"),
    ("US/Mountain", "America/Denver"),
    ("US/Pacific", "America/Los_Angeles"),
    ("Universal", "UTC"),
    ("Zulu", "UTC"),
];

/// Swift's `TimeZone`: an IANA zone or a fixed offset. Equality, ordering and hashing use [`Zone::identifier`].
/// The rules engine is private; ask the zone for owned domain values instead.
///
/// ```compile_fail,E0599
/// use calendar_core::time::Zone;
/// let zone = Zone::utc();
/// let _ = zone.as_jiff();
/// ```
#[derive(Clone, Debug)]
pub struct Zone {
    identifier: String,
    tz: TimeZone,
}

impl Zone {
    /// `TimeZone(identifier:)`: the exact spelling of an identifier Foundation knows (case matters), or one of the
    /// custom forms `GMT+5`, `GMT-0530`, `UTC+1`, `GMT+05:30`. `UTC` is reported as `GMT`, as Foundation does.
    pub fn named(identifier: &str) -> Option<Zone> {
        if let Some(seconds) = custom_offset(identifier) {
            return Zone::fixed(seconds);
        }
        if identifier == "UTC" {
            return Some(Zone::utc());
        }
        if !plausible_identifier(identifier) {
            return None;
        }
        let exact = |name: &str| {
            TimeZone::get(name)
                .ok()
                .filter(|tz| tz.iana_name() == Some(name))
        };
        let tz = exact(identifier).or_else(|| {
            let (_, target) = ALIASES.iter().find(|(spelled, _)| *spelled == identifier)?;
            exact(target)
        })?;
        Some(Zone {
            identifier: identifier.to_string(),
            tz,
        })
    }

    /// `TimeZone(secondsFromGMT:)`: nil beyond 18 hours. The identifier is `GMT`, or `GMT+HHMM` / `GMT-HHMM` with the offset
    /// rounded to the nearest minute.
    pub fn fixed(seconds_from_gmt: i32) -> Option<Zone> {
        if seconds_from_gmt.unsigned_abs() > MAX_FIXED_OFFSET_SECONDS.unsigned_abs() {
            return None;
        }
        let offset = Offset::from_seconds(seconds_from_gmt).ok()?;
        // The identifier names whole minutes, rounded half up (`GMT+0131` for 5,445 s); under 30 s it is `GMT`.
        let minutes = (seconds_from_gmt.unsigned_abs() + 30) / 60;
        let identifier = if minutes == 0 {
            "GMT".to_string()
        } else {
            let sign = if seconds_from_gmt < 0 { '-' } else { '+' };
            format!("GMT{sign}{:02}{:02}", minutes / 60, minutes % 60)
        };
        Some(Zone {
            identifier,
            tz: TimeZone::fixed(offset),
        })
    }

    /// `TimeZone(identifier: "UTC")`, whose identifier Foundation reports as `GMT`.
    pub fn utc() -> Zone {
        Zone {
            identifier: "GMT".to_string(),
            tz: TimeZone::UTC,
        }
    }

    /// The zone's identifier, such as `Europe/Paris` or `GMT`.
    pub fn identifier(&self) -> &str {
        &self.identifier
    }

    /// `secondsFromGMT(for:)`.
    pub fn offset_seconds(&self, at: Timestamp) -> i32 {
        self.tz.to_offset(at.instant).seconds()
    }

    /// The calendar fields of `at` as this zone sees it (Foundation's `Calendar.dateComponents`): the civil year,
    /// month, day, hour, minute, second and weekday, with 1 = Sunday. Unambiguous by construction: an instant names
    /// exactly one civil time. The domain's [`civil`](crate::civil) operations build on this query.
    pub fn components(&self, at: Timestamp) -> crate::civil::Components {
        let dt = self.tz.to_datetime(at.instant);
        crate::civil::Components {
            year: i64::from(dt.year()),
            month: i64::from(dt.month()),
            day: i64::from(dt.day()),
            hour: i64::from(dt.hour()),
            minute: i64::from(dt.minute()),
            second: i64::from(dt.second()),
            weekday: i64::from(dt.weekday().to_sunday_one_offset()),
        }
    }

    /// `nextDaylightSavingTimeTransition(after:)`: the first change of the zone's total offset strictly after `at`.
    /// Foundation counts a change of the standard offset (Europe/Moscow 2011) alongside daylight-saving jumps, and so
    /// does this search; an abbreviation change alone does not count. `None` when the zone has no later change: a
    /// fixed offset zone answers `None` at every instant.
    ///
    /// This is total: every instant of [`Timestamp`] is inside the zone database's range (they are one range, pinned
    /// by `the_instant_range_is_the_zone_database_range`), so the question never fails or falls back to another
    /// instant. The answer is owned data: no method of the zone database is exposed.
    pub fn next_transition(&self, after: Timestamp) -> Option<ZoneTransition> {
        // The search limit matches the previous seam's: a zone database with only abbreviation changes ends long
        // before this, and a live zone's offset changes stay far under it.
        const SEARCH_LIMIT: usize = 10_000;
        for transition in self.tz.following(after.instant).take(SEARCH_LIMIT) {
            // The database's own instant, wrapped directly: both types share one range (the newtype holds the backing
            // value), so this cannot fail and no instant is ever refused or substituted.
            let at = Timestamp::from_jiff(transition.timestamp());
            if transition.offset().seconds() != self.offset_seconds(add_seconds(at, -1.0)) {
                return Some(ZoneTransition {
                    at,
                    offset_seconds: transition.offset().seconds(),
                });
            }
        }
        None
    }

    /// The zone database's own daylight flag at `at`. Callers that need Foundation's interpretation of "negative"
    /// daylight time (for example, in Dublin or Casablanca) apply that convention separately.
    pub fn is_dst(&self, at: Timestamp) -> bool {
        self.tz.to_offset_info(at.instant).dst().is_dst()
    }
}

/// One change of a zone's total offset, owned data the caller can hold without the rules engine: the instant the
/// new offset takes force and the offset in force from then. Built by [`Zone::next_transition`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZoneTransition {
    /// The instant the new offset takes force.
    pub at: Timestamp,
    /// The offset from UTC in force from `at`, in seconds east of Greenwich.
    pub offset_seconds: i32,
}

/// Only the characters of IANA names, so no lookup can be steered at a path (`../etc/localtime`).
fn plausible_identifier(identifier: &str) -> bool {
    !identifier.is_empty()
        && identifier.len() <= 64
        && identifier
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-' | b'/'))
        && !identifier.starts_with('/')
        && !identifier.ends_with('/')
        && !identifier.contains("//")
}

/// `GMT` or `UTC` followed by a sign and `h`, `hh`, `hhmm` or `hh:mm` (hours up to 23, minutes up to 59).
fn custom_offset(identifier: &str) -> Option<i32> {
    let rest = identifier
        .strip_prefix("GMT")
        .or_else(|| identifier.strip_prefix("UTC"))?;
    let (sign, digits) = match rest.as_bytes().first()? {
        b'+' => (1, &rest[1..]),
        b'-' => (-1, &rest[1..]),
        _ => return None,
    };
    let (hours, minutes) = match digits.split_once(':') {
        Some((h, m)) if (1..=2).contains(&h.len()) && m.len() == 2 => (h, m),
        Some(_) => return None,
        None => match digits.len() {
            1 | 2 => (digits, "00"),
            4 => digits.split_at(2),
            _ => return None,
        },
    };
    if !hours.bytes().all(|b| b.is_ascii_digit()) || !minutes.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (h, m): (i32, i32) = (hours.parse().ok()?, minutes.parse().ok()?);
    if h > 23 || m > 59 {
        return None;
    }
    Some(sign * (h * 3600 + m * 60))
}

impl PartialEq for Zone {
    fn eq(&self, other: &Zone) -> bool {
        self.identifier == other.identifier
    }
}

impl Eq for Zone {}

impl PartialOrd for Zone {
    fn partial_cmp(&self, other: &Zone) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Zone {
    fn cmp(&self, other: &Zone) -> Ordering {
        self.identifier.cmp(&other.identifier)
    }
}

impl Hash for Zone {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.identifier.hash(state);
    }
}

/// Foundation's `DateInterval`: `contains` includes both ends and `intersects` is true when the intervals only touch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DateInterval {
    /// First instant of the interval.
    pub start: Timestamp,
    /// Last instant of the interval; not before `start`.
    pub end: Timestamp,
}

impl DateInterval {
    /// Stores both ends as given. Foundation traps when `end` is before `start`; callers here never rely on that.
    pub fn new(start: Timestamp, end: Timestamp) -> DateInterval {
        DateInterval { start, end }
    }

    /// Seconds from `start` to `end`.
    pub fn duration(&self) -> f64 {
        seconds_between(self.start, self.end)
    }

    /// `start <= t <= end`.
    pub fn contains(&self, t: Timestamp) -> bool {
        self.start <= t && t <= self.end
    }

    /// True when the intervals overlap or only touch.
    pub fn intersects(&self, other: &DateInterval) -> bool {
        self.start <= other.end && other.start <= self.end
    }
}

/// `Date.addingTimeInterval`: the sum is rounded to the nearest nanosecond. A NaN leaves `t` unchanged; a result
/// beyond the range of `Timestamp` saturates.
pub fn add_seconds(t: Timestamp, seconds: f64) -> Timestamp {
    t.checked_add_seconds(seconds).unwrap_or(if seconds < 0.0 {
        Timestamp::MIN
    } else {
        Timestamp::MAX
    })
}

/// `to.timeIntervalSince(from)`.
pub fn seconds_between(from: Timestamp, to: Timestamp) -> f64 {
    (to.as_nanosecond() - from.as_nanosecond()) as f64 / 1e9
}
