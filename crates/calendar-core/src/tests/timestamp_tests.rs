//! Not ported from Swift: `Timestamp`, the crate's own instant newtype (calendar-connectors issue #72). Pinned here so
//! the port's callers can stop naming `jiff::Timestamp` in their public API without changing what an instant means.

use std::collections::{BTreeSet, HashSet};
use std::time::{Duration, SystemTime};

use crate::Timestamp;

fn parts(second: i64, nanosecond: i32) -> Timestamp {
    Timestamp::from_parts(second, nanosecond).unwrap()
}

fn ms(millisecond: i64) -> Timestamp {
    let second = millisecond.div_euclid(1_000);
    let nano = (millisecond.rem_euclid(1_000) as i32) * 1_000_000;
    parts(second, nano)
}

/// `as_second` and `subsec_nanosecond` are Jiff's: whole seconds truncated toward zero, and a signed fractional
/// remainder. One nanosecond before the epoch is `(0, -1)`, not `(-1, 999_999_999)`.
#[test]
fn signed_epoch_components_are_jiffs() {
    let epoch = parts(0, 0);
    assert_eq!(epoch.as_second(), 0);
    assert_eq!(epoch.subsec_nanosecond(), 0);

    let just_before = parts(0, -1);
    assert_eq!(just_before.as_second(), 0);
    assert_eq!(just_before.subsec_nanosecond(), -1);

    let after = parts(5, 123_456_789);
    assert_eq!(after.as_second(), 5);
    assert_eq!(after.subsec_nanosecond(), 123_456_789);

    let before = parts(-5, -123_456_789);
    assert_eq!(before.as_second(), -5);
    assert_eq!(before.subsec_nanosecond(), -123_456_789);

    // Whole seconds keep a zero remainder on both sides of the epoch.
    assert_eq!(parts(-1, 0).as_second(), -1);
    assert_eq!(parts(-1, 0).subsec_nanosecond(), 0);
}

/// `from_parts` is the inverse of the pair for every canonical instant, and normalizes a mixed-sign pair the way Jiff
/// does: `(-1, 999_999_999)` is `(0, -1)`, one nanosecond before the epoch.
#[test]
fn from_parts_round_trips_and_normalizes_mixed_signs() {
    for (second, nanosecond) in [
        (0, 0),
        (0, -1),
        (0, 1),
        (5, 123_456_789),
        (5, -123_456_789),
        (-5, 123_456_789),
        (-5, -123_456_789),
        (-1, 999_999_999),
        (2, -999_999_999),
        (1_772_973_296, 999_999_999),
        (-62_135_596_800, 0),
    ] {
        let t = parts(second, nanosecond);
        assert_eq!(
            Timestamp::from_parts(t.as_second(), t.subsec_nanosecond()),
            Some(t),
            "({second}, {nanosecond})"
        );
    }

    // Mixed signs resolve to a single signed nanosecond count, as `Timestamp::new` documents.
    assert_eq!(parts(-1, 999_999_999), parts(0, -1));
    assert_eq!(parts(2, -999_999_999), parts(1, 1));
}

/// Out-of-range nanoseconds and instants are refused, not clamped or rounded.
#[test]
fn from_parts_refuses_out_of_range_input() {
    assert_eq!(Timestamp::from_parts(0, 1_000_000_000), None);
    assert_eq!(Timestamp::from_parts(0, -1_000_000_000), None);
    assert_eq!(Timestamp::from_parts(0, i32::MAX), None);
    assert_eq!(Timestamp::from_parts(0, i32::MIN), None);
    // The ends of `i64` seconds are far outside the instant range.
    assert_eq!(Timestamp::from_parts(i64::MAX, 0), None);
    assert_eq!(Timestamp::from_parts(i64::MIN, 0), None);
    // The instant range is still wide: its ends are the years -9999 and 9999.
    assert_eq!(
        Timestamp::from_parts(253_402_207_200, 999_999_999),
        Some(parts(253_402_207_200, 999_999_999))
    );
    assert!(Timestamp::from_parts(253_402_207_201, 0).is_none());
    assert!(Timestamp::from_parts(-377_705_023_201, 0).is_some());
    assert!(Timestamp::from_parts(-377_705_023_202, 0).is_none());
    // At the minimum, a negative remainder is outside the range even though the nanos are in bounds.
    assert!(Timestamp::from_parts(-377_705_023_201, -1).is_none());
    assert!(Timestamp::from_parts(-377_705_023_201, 1).is_some());
}

/// `as_millisecond` and `as_nanosecond` are signed epoch counts, truncated toward zero.
#[test]
fn signed_epoch_counts_are_signed_and_truncated() {
    assert_eq!(ms(5_123).as_millisecond(), 5_123);
    assert_eq!(ms(-5_123).as_millisecond(), -5_123);
    assert_eq!(parts(5, 999_999_999).as_millisecond(), 5_999);
    assert_eq!(parts(-5, -999_999_999).as_millisecond(), -5_999);
    // Sub-millisecond digits are dropped, not rounded.
    assert_eq!(parts(0, 999_999).as_millisecond(), 0);
    assert_eq!(parts(0, -999_999).as_millisecond(), 0);

    assert_eq!(parts(0, 0).as_nanosecond(), 0);
    assert_eq!(parts(0, -1).as_nanosecond(), -1);
    assert_eq!(parts(5, 123_456_789).as_nanosecond(), 5_123_456_789);
    assert_eq!(parts(-5, -123_456_789).as_nanosecond(), -5_123_456_789);
}

#[test]
fn ordering_and_hashing_follow_the_instant() {
    let a = parts(1, 0);
    let b = parts(1, 1);
    let c = parts(2, 0);
    let before = parts(-1, -1);
    assert!(before < a && a < b && b < c);
    assert_eq!(a.cmp(&b), std::cmp::Ordering::Less);
    assert_eq!(a, parts(1, 0));
    assert_ne!(a, b);

    let set: HashSet<Timestamp> = [a, b, c, parts(1, 0)].into_iter().collect();
    assert_eq!(set.len(), 3);
    let sorted: BTreeSet<Timestamp> = [c, b, before, a].into_iter().collect();
    assert_eq!(
        sorted.into_iter().collect::<Vec<_>>(),
        vec![before, a, b, c]
    );
}

#[test]
fn display_is_rfc3339_and_parse_is_its_inverse() {
    let t = parts(1_772_973_296, 0);
    assert_eq!(t.to_string(), "2026-03-08T12:34:56Z");
    assert_eq!(format!("{t:?}"), "2026-03-08T12:34:56Z");

    let fractional = parts(1_772_973_296, 123_456_789);
    assert_eq!(fractional.to_string(), "2026-03-08T12:34:56.123456789Z");

    let pre_epoch = parts(-1, -1);
    assert_eq!(pre_epoch.to_string(), "1969-12-31T23:59:58.999999999Z");
    assert_eq!(parts(0, -1).to_string(), "1969-12-31T23:59:59.999999999Z");

    for t in [t, fractional, pre_epoch, parts(0, 0)] {
        assert_eq!(Timestamp::parse(&t.to_string()), Some(t), "{t}");
    }
    // Offsets and a `Z` suffix both parse; the instant is what it names.
    assert_eq!(
        Timestamp::parse("2026-03-08T13:34:56+01:00"),
        Some(parts(1_772_973_296, 0))
    );

    assert_eq!(Timestamp::parse(""), None);
    assert_eq!(Timestamp::parse("not a timestamp"), None);
    assert_eq!(Timestamp::parse("2026-03-08"), None);
    assert_eq!(Timestamp::parse("2026-03-08T12:34:56"), None);
}

/// Jiff 0.2.42 rounded fractional UTC offsets to whole seconds, half away from zero.
#[test]
fn fractional_offsets_preserve_the_persisted_instant() {
    for (text, expected, wire) in [
        (
            "1970-01-01T00:00:00+00:00:00.499999999",
            parts(0, 0),
            "1970-01-01T00:00:00Z",
        ),
        (
            "1970-01-01T00:00:00+00:00:00.5",
            parts(-1, 0),
            "1969-12-31T23:59:59Z",
        ),
        (
            "19700101T000000-000000,5[UTC]",
            parts(1, 0),
            "1970-01-01T00:00:01Z",
        ),
        (
            "1970-01-01T00:00:00.25+00:00:00.5",
            parts(0, -750_000_000),
            "1969-12-31T23:59:59.25Z",
        ),
    ] {
        assert_eq!(Timestamp::parse(text), Some(expected), "{text}");
        let json = serde_json::to_string(text).unwrap();
        let decoded: Timestamp = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, expected, "{text}");
        assert_eq!(
            serde_json::to_string(&decoded).unwrap(),
            format!("\"{wire}\"")
        );
    }
    let overflowing_offset = "1970-01-01T00:00:00+25:59:59.5";
    assert_eq!(Timestamp::parse(overflowing_offset), None);
    let json = serde_json::to_string(overflowing_offset).unwrap();
    assert!(serde_json::from_str::<Timestamp>(&json).is_err());
}

// Jiff 0.2.42 release builds accepted these reads even though the instant precedes its documented minimum.
fn assert_timestamp_read_rejected(input: &str) {
    assert_eq!(Timestamp::parse(input), None, "{input}");
    let json = serde_json::to_string(input).unwrap();
    assert!(serde_json::from_str::<Timestamp>(&json).is_err(), "{input}");
}

#[test]
fn timestamp_reads_reject_utc_below_min() {
    assert_timestamp_read_rejected("-009999-01-02T01:59:58.999999999Z");
}

#[test]
fn timestamp_reads_reject_rounded_fractional_offset_below_min() {
    assert_timestamp_read_rejected("-009999-01-02T01:59:58.999999999-00:00:00.4");
}

#[test]
fn timestamp_reads_round_trip_min_and_max() {
    for (text, bound) in [
        ("-009999-01-02T01:59:59Z", Timestamp::MIN),
        ("9999-12-30T22:00:00.999999999Z", Timestamp::MAX),
    ] {
        assert_eq!(Timestamp::parse(text), Some(bound), "{text}");
        let json = serde_json::to_string(text).unwrap();
        let decoded: Timestamp = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, bound, "{text}");
        assert_eq!(serde_json::to_string(&decoded).unwrap(), json);
    }
}

#[test]
fn timestamp_reads_still_round_fractional_offset_just_inside_min() {
    let text = "-009999-01-02T01:59:59.000000001-00:00:00.4";
    let expected = Timestamp::from_nanosecond(Timestamp::MIN.as_nanosecond() + 1).unwrap();
    assert_eq!(Timestamp::parse(text), Some(expected));
    let json = serde_json::to_string(text).unwrap();
    let decoded: Timestamp = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, expected);
    assert_eq!(
        serde_json::to_string(&decoded).unwrap(),
        "\"-009999-01-02T01:59:59.000000001Z\""
    );
}

/// The wire form does not change: the newtype encodes exactly as the `jiff::Timestamp` it wraps.
#[test]
fn serde_matches_the_jiff_wire_format() {
    for (second, nanosecond) in [
        (0, 0),
        (1_772_973_296, 0),
        (1_772_973_296, 123_456_789),
        (-1, -1),
    ] {
        let t = parts(second, nanosecond);
        let jiff = jiff::Timestamp::new(second, nanosecond).unwrap();
        let ours = serde_json::to_string(&t).unwrap();
        assert_eq!(ours, serde_json::to_string(&jiff).unwrap());
        assert_eq!(serde_json::from_str::<Timestamp>(&ours).unwrap(), t);
    }

    assert!(serde_json::from_str::<Timestamp>("\"not a timestamp\"").is_err());
    assert!(serde_json::from_str::<Timestamp>("0").is_err());
}

/// 0001-01-01T00:00:00Z: a Unix `SystemTime` holds it (signed seconds); a Windows one cannot, because its `FILETIME`
/// counts 100 ns ticks from 1601.
const YEAR_ONE_SECOND: i64 = -62_135_596_800;

/// 1601-01-01T00:00:00Z, the earliest instant a Windows `SystemTime` can hold and the `FILETIME` zero point.
const WINDOWS_FLOOR_SECOND: i64 = -11_644_473_600;

/// `SystemTime` interop is checked: an instant the host clock cannot name exactly is refused rather than rounded.
/// Whole seconds from the Windows floor onward are exact on every platform.
#[test]
fn system_time_interop_is_checked_not_rounded() {
    assert_eq!(
        Timestamp::from_system_time(SystemTime::UNIX_EPOCH),
        Some(parts(0, 0))
    );

    for second in [0, 1, 1_772_973_296, -1, WINDOWS_FLOOR_SECOND] {
        let t = parts(second, 0);
        let system = t.as_system_time().expect("whole seconds are exact");
        assert_eq!(Timestamp::from_system_time(system), Some(t));
        let expected = if second >= 0 {
            SystemTime::UNIX_EPOCH + Duration::from_secs(second.unsigned_abs())
        } else {
            SystemTime::UNIX_EPOCH - Duration::from_secs(second.unsigned_abs())
        };
        assert_eq!(system, expected);
    }

    // The epoch is not "slightly rounded": one nanosecond away from it is a different instant. Each neighbour must
    // round-trip exactly where the host can name it, so this loop cannot pass by skipping every case.
    let neighbours = [parts(0, 1), parts(0, -1), parts(-1, -1)];
    for t in neighbours {
        #[cfg(not(windows))]
        {
            let system = t
                .as_system_time()
                .expect("1 ns resolution names this exactly");
            let back =
                Timestamp::from_system_time(system).expect("a SystemTime we made is in range");
            assert_eq!(back, t, "round trip changed {t}");
            assert_ne!(back, parts(0, 0), "{t} collapsed onto the epoch");
        }
        #[cfg(windows)]
        {
            // Off the 100 ns grid, so Windows must refuse it rather than round it onto a nearby tick.
            assert_eq!(
                t.as_system_time(),
                None,
                "{t} is off the 100 ns grid and must be refused"
            );
        }
    }
}

/// An instant before 1601 is outside what a Windows `SystemTime` can hold, and asking for it is refused rather than
/// panicking. This is the regression pinned: building a `SystemTime` by rounding a Jiff `Timestamp` panicked inside
/// Jiff's `From` impl (`checked_sub(..).expect(..)`) on Windows for any instant before its 1601 floor, before the
/// exact round-trip check here could refuse it. A Unix `SystemTime` names these instants exactly.
#[test]
fn instants_before_1601_are_refused_not_panicking() {
    let year_one = parts(YEAR_ONE_SECOND, 0);

    #[cfg(not(windows))]
    {
        for t in [year_one, Timestamp::MIN] {
            let system = t
                .as_system_time()
                .expect("Unix SystemTime holds signed seconds");
            assert_eq!(Timestamp::from_system_time(system), Some(t));
        }
    }
    #[cfg(windows)]
    {
        for t in [year_one, Timestamp::MIN] {
            assert_eq!(t.as_system_time(), None, "before the 1601 floor");
        }
    }

    // The floor itself is in range on both platforms, and it is exact.
    let floor = parts(WINDOWS_FLOOR_SECOND, 0);
    let system = floor.as_system_time().expect("the 1601 floor is exact");
    assert_eq!(Timestamp::from_system_time(system), Some(floor));

    // 100 ns before the floor is outside it on Windows, and Unix still names it.
    let below_floor = Timestamp::from_nanosecond(floor.as_nanosecond() - 100)
        .expect("still inside the instant range");
    #[cfg(not(windows))]
    assert!(below_floor.as_system_time().is_some());
    #[cfg(windows)]
    assert_eq!(below_floor.as_system_time(), None);
}

/// Windows `SystemTime` resolves to 100 ns, so a nanosecond value off that grid is refused there and kept on Unix.
#[test]
fn sub_microsecond_alignment_is_platform_checked() {
    let precise = parts(1_772_973_296, 123_456_789);
    #[cfg(not(windows))]
    {
        let system = precise.as_system_time().expect("1 ns resolution");
        assert_eq!(
            system,
            SystemTime::UNIX_EPOCH + Duration::new(1_772_973_296, 123_456_789)
        );
        assert_eq!(Timestamp::from_system_time(system), Some(precise));
    }
    #[cfg(windows)]
    assert_eq!(precise.as_system_time(), None, "100 ns cannot name 1 ns");

    // A multiple of 100 ns is exact everywhere, including on the 100 ns grid itself: 0 and 900 ns.
    for nanosecond in [123_456_700, 0, 900] {
        let aligned = parts(1_772_973_296, nanosecond);
        let system = aligned.as_system_time().expect("100 ns resolution");
        assert_eq!(Timestamp::from_system_time(system), Some(aligned));
    }
}

/// `Timestamp`'s range is the backing library's range, unchanged. The newtype wraps those constants rather than
/// choosing bounds of its own, so the nanoseconds of any `Timestamp` are always one the backing library can name.
/// `calendar-ical` relies on this to convert an instant for a zone-database lookup without a fallback instant: pinning
/// it here fails loudly if either range is ever narrowed, instead of those lookups silently answering about 1970.
#[test]
fn the_instant_range_is_the_zone_database_range() {
    assert_eq!(
        Timestamp::MIN.as_nanosecond(),
        jiff::Timestamp::MIN.as_nanosecond()
    );
    assert_eq!(
        Timestamp::MAX.as_nanosecond(),
        jiff::Timestamp::MAX.as_nanosecond()
    );
    assert_eq!(
        Timestamp::UNIX_EPOCH.as_nanosecond(),
        jiff::Timestamp::UNIX_EPOCH.as_nanosecond()
    );

    // Every instant this type can name converts, including both ends and the values just inside them.
    for t in [
        Timestamp::MIN,
        Timestamp::MAX,
        Timestamp::UNIX_EPOCH,
        parts(Timestamp::MIN.as_second(), 0),
        parts(Timestamp::MAX.as_second(), 0),
    ] {
        assert!(
            jiff::Timestamp::from_nanosecond(t.as_nanosecond()).is_ok(),
            "{t} must convert"
        );
    }
}
