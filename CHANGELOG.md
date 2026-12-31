# Changelog

All notable functional and security changes to `calendar-connectors` are
recorded here. Releases use `X.Y.Z` tags; see the
[releases page](https://github.com/binary-companion/calendar-connectors/releases)
for downloadable source and verification files.

## Changelog

### Unreleased

- A failed CI or Release run is now rerun up to three times, 10 minutes
  apart, when every failed or cancelled job never got a runner. The release
  wait step waits for those retries instead of failing at once. No runtime
  change.
- The release notification to `timetug-shared` now runs after a manual
  recovery release. The notify job's condition overrides the default
  `success()`, which skipped it when the push-only preflight job was skipped.
  No runtime change.
- The release workflow fetches the newly created release tag before it builds
  the source archive, and recovery keeps an existing release while adding its
  assets. No runtime change.
- Add OSPS Baseline documentation, DCO enforcement, dependency and static
  analysis checks, and signed source release manifests. No runtime behaviour
  change.
- The DCO check accepts Dependabot's fixed sign-off when GitHub verifies the
  commit as GitHub-signed and attributed to the Dependabot account. Other
  commits still need an author-matching sign-off. No runtime change.
- Google change polling no longer reports a change on every poll for a
  calendar that rejects the sync token Google has just issued (seen with public
  holiday calendars). After a 410, a change is reported only when the new
  listing yields a different token or changed items were already seen.
- CalDAV polling saves its sync state in one all-or-nothing batch. A failed
  save returns `Failure::Host` when the poll found no change; a change it found
  is still returned and is repeated by the next poll.

### 3.0.5 - 2026-12-29

- Add OpenSSF Scorecard and OSPS Baseline workflows and badges
  ([#87](https://github.com/binary-companion/calendar-connectors/pull/87)).
  No runtime change.

### 3.0.4 - 2026-12-24

- Update `quick-xml` from 0.42.0 to 0.43.0
  ([#81](https://github.com/binary-companion/calendar-connectors/pull/81)).
  Security-relevant dependency refresh; no public API change.

### 3.0.3 - 2026-12-24

- Update `tokio` from 1.54.1 to 1.55.0
  ([#82](https://github.com/binary-companion/calendar-connectors/pull/82)).
  Security-relevant dependency refresh; no public API change.

### 3.0.2 - 2026-12-24

- Stop Dependabot from proposing backwards moves of the `calendar-*` git
  dependency pin ([#80](https://github.com/binary-companion/calendar-connectors/pull/80)).
  Release tooling change only.

### 3.0.1 - 2026-12-24

- Update the `actions/create-github-app-token` workflow pin to v3.5.0
  ([#77](https://github.com/binary-companion/calendar-connectors/pull/77)).
  Release workflow maintenance only.

### 3.0.0 - 2026-12-15

- Move the public time API to Jiff 1.1.1 and `calendar_core::Timestamp`,
  reject timestamps that resolve below `Timestamp::MIN`, and remove public Jiff
  accessors ([#75](https://github.com/binary-companion/calendar-connectors/pull/75)).
  Breaking public Rust API change; persisted and wire formats are unchanged.
  The previous debug-build panic on out-of-range timestamps is fixed by
  rejecting those inputs.
