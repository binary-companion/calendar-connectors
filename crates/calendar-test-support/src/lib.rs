//! Rust port of the Swift product `CalendarTestSupport`: fakes and conformance checks for tests.
//!
//! This is a normal library (other repositories' tests use it), so its public items are not `cfg(test)`. Its
//! conformance helpers return the violations they found; the tests that use them assert on the result.
//!
//! Every file of the Swift target is ported: `AllDayConformance`, `CollectingDiagnosticLog`,
//! `FakeExternalTokenSource`, `FakeTransport` (with `TestNow` and the response builders), `FakeWritableSource`,
//! `ProvidedFieldsConformance` and `WritableSourceConformance`. `live` (Unix only) holds the helpers of the opt-in live
//! write smoke tests of the Google and Microsoft crates.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

pub mod all_day_conformance;
pub mod collecting_diagnostic_log;
pub mod fake_external_token_source;
pub mod fake_transport;
pub mod fake_writable_source;
pub mod in_flight_probe;
pub mod lcg;
#[cfg(unix)]
pub mod live;
pub mod oauth_redirect;
pub mod provided_fields_conformance;
pub mod sleep_recorder;
pub mod writable_source_conformance;

use calendar_core::write::event_patch::EventPatch;

/// A hand-built patch (no base): `EventPatch::default()` with the fields `set` assigns. `EventPatch` keeps its `base`
/// private (Swift `private(set)`), so struct update syntax is not available outside `calendar-core`. Swift's
/// `EventPatch(title: ...)` is `hand_patch(|p| p.title = Some(...))`.
pub fn hand_patch(set: impl FnOnce(&mut EventPatch)) -> EventPatch {
    let mut patch = EventPatch::default();
    set(&mut patch);
    patch
}

#[cfg(test)]
mod tests;
