//! Not ported from Swift: the shape of `calendar_core::time`'s public surface (calendar-connectors issue #72, task 1).
//!
//! Slice 1 added the `Timestamp` newtype but left `Now`, `DateInterval`, `Zone::offset_seconds`, `add_seconds` and
//! `seconds_between` naming `jiff::Timestamp`, so every caller still had to depend on the backing library. These tests
//! pin the retargeted signatures, the arithmetic that must not move with them, and the wire form they encode.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::Timestamp;
use crate::time::{DateInterval, Now, Zone, add_seconds, seconds_between};

fn t(second: i64, nanosecond: i32) -> Timestamp {
    Timestamp::from_parts(second, nanosecond).unwrap()
}

fn instant(text: &str) -> Timestamp {
    Timestamp::parse(text).unwrap()
}

/// Every item in scope names `calendar_core::Timestamp` and nothing else. This is a compile-time assertion: it fails
/// to build while the signatures still take or return `jiff::Timestamp` or `Option<Timestamp>`.
#[test]
fn public_signatures_use_the_crate_timestamp() {
    let _: fn(Timestamp, f64) -> Timestamp = add_seconds;
    let _: fn(Timestamp, Timestamp) -> f64 = seconds_between;
    let _: fn(&Zone, Timestamp) -> i32 = Zone::offset_seconds;
    let _: fn(Timestamp, Timestamp) -> DateInterval = DateInterval::new;
    let _: fn(&DateInterval, Timestamp) -> bool = DateInterval::contains;
    let _: fn(&DateInterval) -> f64 = DateInterval::duration;
    let _: fn(&DateInterval, &DateInterval) -> bool = DateInterval::intersects;

    let now: Now = Arc::new(|| t(1_790_000_000, 0));
    assert_eq!(now(), t(1_790_000_000, 0));
}

/// The constructors the retarget needs are domain values: they name no backing-library type.
#[test]
fn constructors_and_bounds_are_domain_values() {
    assert_eq!(Timestamp::UNIX_EPOCH, t(0, 0));
    assert_eq!(Timestamp::MIN.as_second(), -377_705_023_201);
    assert_eq!(Timestamp::MIN.subsec_nanosecond(), 0);
    assert_eq!(Timestamp::MAX.as_second(), 253_402_207_200);
    assert_eq!(Timestamp::MAX.subsec_nanosecond(), 999_999_999);

    assert_eq!(Timestamp::from_second(5), Some(t(5, 0)));
    assert_eq!(Timestamp::from_second(i64::MAX), None);
    assert_eq!(Timestamp::from_millisecond(1_500), Some(t(1, 500_000_000)));
    assert_eq!(Timestamp::from_millisecond(-1), Some(t(0, -1_000_000)));
    assert_eq!(Timestamp::from_nanosecond(1), Some(t(0, 1)));
    assert_eq!(
        Timestamp::from_nanosecond(Timestamp::MAX.as_nanosecond()),
        Some(Timestamp::MAX)
    );
    assert_eq!(Timestamp::from_nanosecond(i128::MAX), None);
}

/// `Date.addingTimeInterval` rounds to the nearest nanosecond, half away from zero.
#[test]
fn add_seconds_rounds_to_nearest_nanosecond() {
    assert_eq!(add_seconds(t(0, 0), 1.5), t(1, 500_000_000));
    assert_eq!(add_seconds(t(0, 0), -0.25), t(0, -250_000_000));
    assert_eq!(add_seconds(t(0, 0), 1.4e-9), t(0, 1));
    assert_eq!(add_seconds(t(0, 0), 1.6e-9), t(0, 2));
    assert_eq!(add_seconds(t(10, 0), -10.0), t(0, 0));
    // The rounding is applied to the whole sum, not a truncation of the fraction.
    assert_eq!(add_seconds(t(0, 400_000_000), 0.2), t(0, 600_000_000));
}

/// A NaN interval leaves the instant alone; it is not an error and does not move the clock.
#[test]
fn add_seconds_leaves_nan_unchanged() {
    for value in [t(0, 0), t(5, 123), t(-7, -1)] {
        assert_eq!(add_seconds(value, f64::NAN), value);
    }
}

/// Out of range saturates at the instant bounds rather than returning `None`: the signature stays `-> Timestamp`.
#[test]
fn add_seconds_saturates_at_both_bounds() {
    assert_eq!(add_seconds(t(0, 0), f64::INFINITY), Timestamp::MAX);
    assert_eq!(add_seconds(t(0, 0), f64::NEG_INFINITY), Timestamp::MIN);
    assert_eq!(add_seconds(t(0, 0), 1e300), Timestamp::MAX);
    assert_eq!(add_seconds(t(0, 0), -1e300), Timestamp::MIN);
    assert_eq!(add_seconds(t(5, 0), 1e30), Timestamp::MAX);
    assert_eq!(add_seconds(t(5, 0), -1e30), Timestamp::MIN);

    // Sub-nanosecond moves keep the bound rather than rolling past it.
    assert_eq!(add_seconds(Timestamp::MAX, -0.4e-9), Timestamp::MAX);
    assert_eq!(add_seconds(Timestamp::MIN, 0.4e-9), Timestamp::MIN);

    // Saturation is idempotent, and it does not wrap around.
    assert_eq!(add_seconds(Timestamp::MAX, 1.0), Timestamp::MAX);
    assert_eq!(add_seconds(Timestamp::MIN, -1.0), Timestamp::MIN);
}

/// `to.timeIntervalSince(from)`: seconds, negative when `to` is earlier, exact for a whole number of nanoseconds.
#[test]
fn seconds_between_keeps_sign_and_rounding() {
    assert_eq!(seconds_between(t(1_000, 0), t(3_500, 0)), 2_500.0);
    assert_eq!(seconds_between(t(3_500, 0), t(1_000, 0)), -2_500.0);
    assert_eq!(seconds_between(t(5, 0), t(5, 0)), 0.0);
    assert_eq!(seconds_between(t(0, 0), t(0, 1)), 1e-9);
    assert_eq!(seconds_between(t(0, 1), t(0, 0)), -1e-9);
    // Sub-nanosecond differences survive the single division, as they did before.
    assert_eq!(seconds_between(t(0, 0), t(1, 1)), 1.000_000_001);
    assert_eq!(
        seconds_between(Timestamp::MIN, Timestamp::MAX),
        (Timestamp::MAX.as_nanosecond() - Timestamp::MIN.as_nanosecond()) as f64 / 1e9
    );
}

/// `DateInterval` includes both ends, and `intersects` is true when the intervals only touch.
#[test]
fn date_interval_boundaries_are_inclusive() {
    let interval = DateInterval::new(t(0, 0), t(10_000, 0));
    assert!(interval.contains(t(0, 0)));
    assert!(interval.contains(t(10_000, 0)));
    assert!(interval.contains(t(0, 1)));
    assert!(!interval.contains(t(0, -1)));
    assert!(!interval.contains(t(10_000, 1)));

    // A single-instant interval contains exactly that instant.
    let point = DateInterval::new(t(7, 0), t(7, 0));
    assert!(point.contains(t(7, 0)));
    assert!(!point.contains(t(7, 1)));
    assert_eq!(point.duration(), 0.0);

    let touching = DateInterval::new(t(10_000, 0), t(20_000, 0));
    assert!(interval.intersects(&touching));
    assert!(touching.intersects(&interval));
    assert!(interval.intersects(&interval));
    let one_nanosecond_later = DateInterval::new(t(10_000, 1), t(20_000, 0));
    assert!(!interval.intersects(&one_nanosecond_later));

    // The whole range, the way a caller asks for everything.
    let everything = DateInterval::new(Timestamp::MIN, Timestamp::MAX);
    assert!(everything.contains(Timestamp::MIN));
    assert!(everything.contains(Timestamp::MAX));
    assert!(everything.contains(t(0, 0)));
}

/// `Zone::offset_seconds` reads the instant it is given, including on either side of a daylight-saving change.
#[test]
fn zone_offset_reads_the_given_instant() {
    let new_york = Zone::named("America/New_York").unwrap();
    assert_eq!(
        new_york.offset_seconds(instant("2026-01-15T12:00:00Z")),
        -18_000
    );
    assert_eq!(
        new_york.offset_seconds(instant("2026-07-15T12:00:00Z")),
        -14_400
    );
    assert_eq!(Zone::utc().offset_seconds(Timestamp::UNIX_EPOCH), 0);
}

/// The wire form is frozen: these are the bytes the same values produced before the retarget, captured from
/// `jiff::Timestamp` at the parent commit. The newtype serializes and deserializes exactly as Jiff does.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Wire {
    #[serde(with = "crate::json::swift_reference_date")]
    swift: Timestamp,
    #[serde(with = "crate::json::millis_since_1970")]
    millis: Timestamp,
    #[serde(
        with = "crate::json::swift_reference_date::option",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    optional: Option<Timestamp>,
    plain: Timestamp,
}

#[test]
fn encoded_form_is_unchanged_from_the_parent_commit() {
    let exact = instant("2027-01-15T07:50:00Z");
    let fractional = instant("2027-01-15T07:50:00.123456789Z");
    let before_epoch = instant("1969-12-31T23:59:59.999999999Z");

    for (value, expected) in [
        (
            exact,
            r#"{"swift":821692200,"millis":1799999400000,"optional":821692200,"plain":"2027-01-15T07:50:00Z"}"#,
        ),
        (
            fractional,
            r#"{"swift":821692200.1234568,"millis":1799999400123.4568,"optional":821692200.1234568,"plain":"2027-01-15T07:50:00.123456789Z"}"#,
        ),
        (
            Timestamp::MIN,
            r#"{"swift":-378683330401,"millis":-377705023201000,"optional":-378683330401,"plain":"-009999-01-02T01:59:59Z"}"#,
        ),
        (
            Timestamp::MAX,
            r#"{"swift":252423900001,"millis":253402207201000,"optional":252423900001,"plain":"9999-12-30T22:00:00.999999999Z"}"#,
        ),
        (
            Timestamp::UNIX_EPOCH,
            r#"{"swift":-978307200,"millis":0,"optional":-978307200,"plain":"1970-01-01T00:00:00Z"}"#,
        ),
        (
            before_epoch,
            r#"{"swift":-978307200,"millis":-1e-6,"optional":-978307200,"plain":"1969-12-31T23:59:59.999999999Z"}"#,
        ),
    ] {
        let wire = Wire {
            swift: value,
            millis: value,
            optional: Some(value),
            plain: value,
        };
        let text = serde_json::to_string(&wire).unwrap();
        assert_eq!(text, expected, "encoded form changed for {value}");
        // The number modules go through `f64`, so a nanosecond value `f64` cannot hold exactly may decode to a
        // neighbouring instant, and a bound written as an out-of-range `swift_reference_date` number is refused on
        // the way back in while the RFC 3339 field stays exact. Both are unchanged behaviour; the bytes above are
        // what is pinned.
        match serde_json::from_str::<Wire>(&text) {
            Ok(decoded) => assert_eq!(decoded.plain, value, "RFC 3339 field changed for {value}"),
            Err(_) => assert!(
                value == Timestamp::MIN || value == Timestamp::MAX,
                "a finite in-range value stopped decoding: {value}"
            ),
        }
    }

    // An absent optional is omitted, not written as `null`.
    let none = Wire {
        swift: exact,
        millis: exact,
        optional: None,
        plain: exact,
    };
    assert_eq!(
        serde_json::to_string(&none).unwrap(),
        r#"{"swift":821692200,"millis":1799999400000,"plain":"2027-01-15T07:50:00Z"}"#
    );
}
