//! Instants, zones and intervals with Foundation's semantics (conventions section 4).

use std::cmp::Ordering;
use std::fmt;
use std::future::Future;
use std::hash::{Hash, Hasher};
use std::pin::Pin;
use std::sync::Arc;
use std::time::SystemTime;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use jiff::Timestamp as JiffTimestamp;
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
    pub fn as_system_time(&self) -> Option<SystemTime> {
        let system = SystemTime::from(self.instant);
        (JiffTimestamp::try_from(system).ok()? == self.instant).then_some(system)
    }

    /// The instant `system` names. `None` when it falls outside the instant range.
    pub fn from_system_time(system: SystemTime) -> Option<Timestamp> {
        JiffTimestamp::try_from(system)
            .ok()
            .map(Timestamp::from_jiff)
    }

    /// The instant an RFC 3339 timestamp string names (an offset other than `Z` resolves to its UTC instant); `None`
    /// for text that is not one.
    pub fn parse(text: &str) -> Option<Timestamp> {
        text.parse::<JiffTimestamp>().ok().map(Timestamp::from_jiff)
    }

    /// Wraps the backing library's value, for this module's own conversions.
    fn from_jiff(instant: JiffTimestamp) -> Timestamp {
        Timestamp { instant }
    }

    /// The backing library's value, for this crate's conversions. Crate-private: no public accessor names Jiff.
    pub(crate) fn as_jiff(self) -> JiffTimestamp {
        self.instant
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

/// An instant encodes as its RFC 3339 text, exactly as the previous `jiff::Timestamp` field did.
impl Serialize for Timestamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.instant.serialize(serializer)
    }
}

/// Decoding accepts the same RFC 3339 text the previous `jiff::Timestamp` field accepted.
impl<'de> Deserialize<'de> for Timestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Timestamp, D::Error> {
        JiffTimestamp::deserialize(deserializer).map(Timestamp::from_jiff)
    }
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

    /// The underlying `jiff` time zone.
    pub fn as_jiff(&self) -> &TimeZone {
        &self.tz
    }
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
    if seconds.is_nan() {
        return t;
    }
    let nanos = (seconds * 1e9).round();
    if nanos >= 1e30 {
        return Timestamp::MAX;
    }
    if nanos <= -1e30 {
        return Timestamp::MIN;
    }
    let total = t.as_nanosecond().saturating_add(nanos as i128);
    Timestamp::from_nanosecond(total).unwrap_or(if total < 0 {
        Timestamp::MIN
    } else {
        Timestamp::MAX
    })
}

/// `to.timeIntervalSince(from)`.
pub fn seconds_between(from: Timestamp, to: Timestamp) -> f64 {
    (to.as_nanosecond() - from.as_nanosecond()) as f64 / 1e9
}
